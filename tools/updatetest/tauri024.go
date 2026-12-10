package main

// `updatetest tauri024`: a 0.24 Bakin (the Tauri app, tauri-plugin-updater 2.14.1) updating to the
// 1.0 native installer, done the way that plugin does it (PLAN-1.0 β B3, QA C534–C537). The 0.24
// can't be changed any more: whatever 1.0 publishes has to work with the code it already has.
//
// What the plugin does on Windows, step by step (updater.rs of 2.14.1), and this client too:
//  1. GET the feed (Tauri's static latest.json) and compare `version` with the running one (semver).
//  2. Take `platforms["windows-x86_64-nsis"]`, else `platforms["windows-x86_64"]` (the 0.24 is an
//     NSIS install); both `url` and `signature` must be there. `windows-x86_64-zip` (the native
//     app's own package) is never looked at.
//  3. Download `url` whole, then check the minisign signature against the public key compiled
//     into the 0.24 (legacy signatures allowed; a `version:` in the trusted comment must be the
//     announced one).
//  4. The bytes must be an exe (MZ) or an MSI; an exe is written to a temp `.exe` and started with
//     ShellExecute: `"<setup>" /P /UPDATE /R /ARGS <the 0.24's own args, escaped> <installer args>`
//     (installMode passive; restart after install), and the 0.24 exits right away.
//
// Nothing goes online: the feed and the packages are served on 127.0.0.1 (the feed's URLs are
// pointed there by their file names), and the key is made for the run (or a dry run's).
//
//	go -C tools/updatetest run . tauri024 -setup <setup.exe> -work <dir> [-run] [-extra "<args>"]
//	    makes a feed like release.ps1's (signed with a key made for this run) and checks that a
//	    0.24 refuses a tampered and a cut download and takes the good one; with -run it starts the
//	    installer as the plugin would (-extra: the test's /TESTROOT=…) and waits for it.
//	go -C tools/updatetest run . tauri024 -feed <latest.json> -pub <run-key.pub> -dir <folder>
//	    reads a feed release.ps1 -DryRun wrote and checks that a 0.24 would take it (never runs it).

import (
	"crypto/ed25519"
	"encoding/base64"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"net/http"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"time"

	"golang.org/x/crypto/blake2b"
)

type tauriPlatform struct {
	URL       string `json:"url"`
	Signature string `json:"signature"`
}

type tauriFeed struct {
	Version   string                   `json:"version"`
	Notes     string                   `json:"notes"`
	PubDate   string                   `json:"pub_date"`
	Platforms map[string]tauriPlatform `json:"platforms"`
}

// semverLess: a < b for x.y.z[-pre] (a pre-release is older than its release), like the plugin's
// `semver::Version` comparison for the versions Bakin uses.
func semverLess(a, b string) bool {
	parse := func(v string) ([3]int, string) {
		v = strings.TrimPrefix(v, "v")
		v, _, _ = strings.Cut(v, "+")
		main, pre, _ := strings.Cut(v, "-")
		var n [3]int
		for i, p := range strings.SplitN(main, ".", 3) {
			n[i], _ = strconv.Atoi(p)
		}
		return n, pre
	}
	an, ap := parse(a)
	bn, bp := parse(b)
	for i := 0; i < 3; i++ {
		if an[i] != bn[i] {
			return an[i] < bn[i]
		}
	}
	if ap == bp {
		return false
	}
	if ap == "" {
		return false
	}
	if bp == "" {
		return true
	}
	return ap < bp
}

func b64Text(s string) (string, error) {
	b, err := base64.StdEncoding.DecodeString(strings.TrimSpace(s))
	if err != nil {
		return "", err
	}
	return string(b), nil
}

// verifyLikeThePlugin is minisign-verify's `PublicKey::verify(data, sig, allow_legacy = true)` and
// the plugin's signed-version rule.
func verifyLikeThePlugin(data []byte, sigB64, pubB64, announced string) error {
	pubText, err := b64Text(pubB64)
	if err != nil {
		return fmt.Errorf("public key: %v", err)
	}
	var pubRaw []byte
	for _, l := range strings.Split(strings.ReplaceAll(pubText, "\r", ""), "\n") {
		if l != "" && !strings.HasPrefix(l, "untrusted comment:") {
			pubRaw, err = base64.StdEncoding.DecodeString(l)
			break
		}
	}
	if err != nil || len(pubRaw) != 42 || string(pubRaw[:2]) != "Ed" {
		return fmt.Errorf("public key: not a minisign key")
	}
	sigText, err := b64Text(sigB64)
	if err != nil {
		return fmt.Errorf("signature: %v", err)
	}
	lines := strings.Split(strings.ReplaceAll(sigText, "\r", ""), "\n")
	if len(lines) < 4 || !strings.HasPrefix(lines[2], "trusted comment: ") {
		return fmt.Errorf("signature: not a minisign signature")
	}
	sigRaw, err := base64.StdEncoding.DecodeString(lines[1])
	if err != nil || len(sigRaw) != 74 {
		return fmt.Errorf("signature: bad signature line")
	}
	global, err := base64.StdEncoding.DecodeString(lines[3])
	if err != nil || len(global) != 64 {
		return fmt.Errorf("signature: bad global signature")
	}
	if string(sigRaw[2:10]) != string(pubRaw[2:10]) {
		return fmt.Errorf("signature: made with another key")
	}
	pk := ed25519.PublicKey(pubRaw[10:])
	msg := data
	switch string(sigRaw[:2]) {
	case "ED":
		h := blake2b.Sum512(data)
		msg = h[:]
	case "Ed": // legacy, allowed by the plugin
	default:
		return fmt.Errorf("signature: unknown algorithm")
	}
	if !ed25519.Verify(pk, msg, sigRaw[10:]) {
		return fmt.Errorf("signature: doesn't match the file")
	}
	trusted := strings.TrimPrefix(lines[2], "trusted comment: ")
	if !ed25519.Verify(pk, append(append([]byte{}, sigRaw[10:]...), []byte(trusted)...), global) {
		return fmt.Errorf("signature: trusted comment tampered")
	}
	for _, f := range strings.Split(trusted, "\t") {
		if v, ok := strings.CutPrefix(f, "version:"); ok {
			if strings.TrimPrefix(v, "v") != strings.TrimPrefix(announced, "v") {
				return fmt.Errorf("signature: signed for %s, announced %s", v, announced)
			}
		}
	}
	return nil
}

// escapeNsisArg is the plugin's escape_nsis_current_exe_arg: std's quoting, plus quotes around
// anything with a `/` so NSIS doesn't read it as one of its own switches.
func escapeNsisArg(a string) string {
	if a != "" && !strings.ContainsAny(a, " \t/") {
		return a
	}
	var b strings.Builder
	b.WriteByte('"')
	backslashes := 0
	for _, r := range a {
		if r == '\\' {
			backslashes++
		} else {
			if r == '"' {
				b.WriteString(strings.Repeat(`\`, backslashes+1))
			}
			backslashes = 0
		}
		b.WriteRune(r)
	}
	b.WriteString(strings.Repeat(`\`, backslashes))
	b.WriteByte('"')
	return b.String()
}

// installerParams is what the plugin passes to the NSIS installer (installMode "passive", restart
// after install), then the installer args (`extra`, the test's switch).
func installerParams(ownArgs []string, extra string) string {
	p := []string{"/P", "/UPDATE", "/R", "/ARGS"}
	for _, a := range ownArgs {
		p = append(p, escapeNsisArg(a))
	}
	if extra != "" {
		p = append(p, extra)
	}
	return strings.Join(p, " ")
}

type tauriResult struct {
	Target string
	Setup  string // the downloaded installer, written as the plugin writes it
	Params string
}

// tauriClient: steps 1–4 above, without starting anything.
func tauriClient(feedURL, current, pubB64, tmp string) (*tauriResult, error) {
	c := &http.Client{Timeout: 60 * time.Second}
	resp, err := c.Get(feedURL)
	if err != nil {
		return nil, err
	}
	body, err := io.ReadAll(resp.Body)
	resp.Body.Close()
	if err != nil || resp.StatusCode != 200 {
		return nil, fmt.Errorf("feed: %d %v", resp.StatusCode, err)
	}
	var f tauriFeed
	if err := json.Unmarshal(body, &f); err != nil {
		return nil, fmt.Errorf("feed: %v", err)
	}
	if !semverLess(current, f.Version) {
		return nil, fmt.Errorf("no update: %s is not newer than %s", f.Version, current)
	}
	var target string
	var p tauriPlatform
	for _, t := range []string{"windows-x86_64-nsis", "windows-x86_64"} {
		if x, ok := f.Platforms[t]; ok && x.URL != "" && x.Signature != "" {
			target, p = t, x
			break
		}
	}
	if target == "" {
		return nil, fmt.Errorf("feed: no windows-x86_64 target for an NSIS install")
	}
	resp, err = c.Get(p.URL)
	if err != nil {
		return nil, fmt.Errorf("download: %v", err)
	}
	data, err := io.ReadAll(resp.Body)
	resp.Body.Close()
	if err != nil || resp.StatusCode != 200 {
		return nil, fmt.Errorf("download: %d %v", resp.StatusCode, err)
	}
	if err := verifyLikeThePlugin(data, p.Signature, pubB64, f.Version); err != nil {
		return nil, err
	}
	if len(data) < 2 || string(data[:2]) != "MZ" {
		return nil, fmt.Errorf("InvalidUpdaterFormat: not an exe")
	}
	setup := filepath.Join(tmp, fmt.Sprintf("bakin-024-update-%d.exe", time.Now().UnixNano()))
	if err := os.WriteFile(setup, data, 0o755); err != nil {
		return nil, err
	}
	return &tauriResult{Target: target, Setup: setup}, nil
}

// serveFeed copies the feed's packages (found by the URLs' file names in `dir`) next to a feed
// whose URLs point at a loopback server, and serves that folder.
func serveFeed(f tauriFeed, dir, serveDir string, mangle func(name string, data []byte) (string, []byte)) (*server, error) {
	if err := os.MkdirAll(serveDir, 0o755); err != nil {
		return nil, err
	}
	s, err := startServer(serveDir)
	if err != nil {
		return nil, err
	}
	out := f
	out.Platforms = map[string]tauriPlatform{}
	for t, p := range f.Platforms {
		name := path.Base(p.URL)
		data, err := os.ReadFile(filepath.Join(dir, name))
		if err != nil {
			return nil, fmt.Errorf("%s: %v", t, err)
		}
		if mangle != nil {
			name, data = mangle(name, data)
		}
		if err := os.WriteFile(filepath.Join(serveDir, name), data, 0o644); err != nil {
			return nil, err
		}
		p.URL = s.url(name)
		out.Platforms[t] = p
	}
	b, _ := json.MarshalIndent(out, "", "  ")
	return s, os.WriteFile(filepath.Join(serveDir, "latest.json"), b, 0o644)
}

func tauri024(args []string) error {
	fs := flag.NewFlagSet("tauri024", flag.ExitOnError)
	setup := fs.String("setup", "", "the 1.0 installer: make a feed for it with a key made for this run")
	feedPath := fs.String("feed", "", "or a feed release.ps1 -DryRun wrote")
	pubPath := fs.String("pub", "", "with -feed: the dry run's public key file")
	dir := fs.String("dir", "", "with -feed: the folder with its packages")
	work := fs.String("work", "", "a folder for this run (under %TEMP%)")
	current := fs.String("current", "0.24.1", "the version the 0.24 says it is")
	version := fs.String("version", "1.0.0", "with -setup: the version the feed announces")
	run := fs.Bool("run", false, "start the installer as the plugin does and wait for it")
	extra := fs.String("extra", "", "installer args after the plugin's (the test's /TESTROOT=…)")
	own := fs.String("args", "", "the 0.24's own arguments (space-separated; e.g. --background)")
	fs.Parse(args)
	if *work == "" {
		return fmt.Errorf("tauri024 needs -work")
	}
	tmp, _ := filepath.Abs(os.TempDir())
	if w, _ := filepath.Abs(*work); !strings.HasPrefix(strings.ToLower(w), strings.ToLower(tmp)) {
		return fmt.Errorf("-work must be under %%TEMP%% (%s)", w)
	}
	if err := os.MkdirAll(*work, 0o755); err != nil {
		return err
	}
	var f tauriFeed
	var pub string
	pkgDir := *dir
	switch {
	case *setup != "":
		data, err := os.ReadFile(*setup)
		if err != nil {
			return err
		}
		k, err := newKey()
		if err != nil {
			return err
		}
		pub = k.pubB64()
		pkgDir = filepath.Join(*work, "release")
		os.MkdirAll(pkgDir, 0o755)
		name := fmt.Sprintf("Bakin_%s_x64-setup.exe", *version)
		if err := os.WriteFile(filepath.Join(pkgDir, name), data, 0o644); err != nil {
			return err
		}
		zipName := fmt.Sprintf("Bakin_%s_x64-native.zip", *version)
		zip, _ := makeZip(map[string][]byte{"bakin.exe": []byte("MZ native")}, []string{"bakin.exe"})
		os.WriteFile(filepath.Join(pkgDir, zipName), zip, 0o644)
		base := "https://github.com/BladeHoly/bakin/releases/download/v" + *version + "/"
		f = tauriFeed{Version: *version, Notes: "## " + *version, PubDate: time.Now().UTC().Format(time.RFC3339), Platforms: map[string]tauriPlatform{
			"windows-x86_64":     {URL: base + name, Signature: k.sign(data, name, "", true)},
			"windows-x86_64-zip": {URL: base + zipName, Signature: k.sign(zip, zipName, "", true)},
		}}
	case *feedPath != "":
		b, err := os.ReadFile(*feedPath)
		if err != nil {
			return err
		}
		if err := json.Unmarshal(b, &f); err != nil {
			return fmt.Errorf("feed: %v", err)
		}
		p, err := os.ReadFile(*pubPath)
		if err != nil {
			return fmt.Errorf("-pub: %v", err)
		}
		pub = strings.TrimSpace(string(p))
		if pkgDir == "" {
			pkgDir = filepath.Dir(*feedPath)
		}
		if *run {
			return fmt.Errorf("-run only with -setup (a dry run's installer is never started here)")
		}
	default:
		return fmt.Errorf("tauri024 needs -setup or -feed")
	}
	if p, ok := f.Platforms["windows-x86_64"]; !ok || !strings.HasSuffix(path.Base(p.URL), "-setup.exe") {
		return fmt.Errorf("the feed's windows-x86_64 is not an installer: %q", p.URL)
	}
	fails := 0
	report := func(name string, err error) {
		if err != nil {
			fails++
			fmt.Printf("FAIL %s — %v\n", name, err)
		} else {
			fmt.Printf("ok   %s\n", name)
		}
	}
	// a tampered download and one cut midway are refused, and nothing is started (only with -setup:
	// the dry run's feed is checked as it is)
	if *setup != "" {
		for _, bad := range []struct{ name, why string }{{"tampered", "C535 un 0.24 rechaza un instalador alterado (firma)"}, {"cut", "C535 un 0.24 rechaza una descarga cortada a mitad"}} {
			kind := bad.name
			s, err := serveFeed(f, pkgDir, filepath.Join(*work, "serve-"+kind), func(name string, data []byte) (string, []byte) {
				if !strings.HasSuffix(name, "-setup.exe") {
					return name, data
				}
				if kind == "cut" {
					return "cut-" + name, data
				}
				d := append([]byte{}, data...)
				d[len(d)/2] ^= 0xff
				return name, d
			})
			if err != nil {
				return err
			}
			r, err := tauriClient(s.url("latest.json"), *current, pub, *work)
			if err == nil {
				os.Remove(r.Setup)
				report(bad.why, fmt.Errorf("took it (%s)", r.Target))
			} else {
				report(bad.why, nil)
			}
			s.ln.Close()
		}
	}
	s, err := serveFeed(f, pkgDir, filepath.Join(*work, "serve"), nil)
	if err != nil {
		return err
	}
	defer s.ln.Close()
	r, err := tauriClient(s.url("latest.json"), *current, pub, *work)
	report("C534 un 0.24 (tauri-plugin-updater 2.14) toma el instalador de la 1.0 del feed: windows-x86_64, firma, exe", err)
	if err == nil && r.Target != "windows-x86_64" {
		report("C534 el 0.24 usa la clave windows-x86_64", fmt.Errorf("took %s", r.Target))
	}
	for _, q := range s.requests() {
		if strings.Contains(q, "-native.zip") {
			report("C534 el 0.24 nunca baja el zip nativo", fmt.Errorf("asked %s", q))
		}
	}
	if err == nil && *run {
		var ownArgs []string
		if *own != "" {
			ownArgs = strings.Fields(*own)
		}
		params := installerParams(ownArgs, *extra)
		fmt.Printf("     el instalador: %s %s\n", filepath.Base(r.Setup), params)
		cmd := exec.Command(r.Setup)
		cmd.SysProcAttr = &syscall.SysProcAttr{CmdLine: `"` + r.Setup + `" ` + params, HideWindow: true}
		err := cmd.Run()
		code := 0
		if err != nil {
			if ee, ok := err.(*exec.ExitError); ok {
				code = ee.ExitCode()
			} else {
				return err
			}
		}
		fmt.Printf("     exit %d\n", code)
		os.WriteFile(filepath.Join(*work, "installer-exit.txt"), []byte(strconv.Itoa(code)), 0o644)
	}
	if r != nil {
		os.Remove(r.Setup)
	}
	if fails > 0 {
		return fmt.Errorf("%d falla(s)", fails)
	}
	return nil
}
