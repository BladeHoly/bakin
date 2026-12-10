// b13shots captures every screen, dialog, menu and state of Bakin in the native window (the
// probe) and in the web/Tauri app (CDP) at the same window sizes, side by side, for the B13
// visual review (PLAN-1.0 B13, QA C611–C616). Generated library and pictures only.
//
//	go -C tools/b13shots run . -native <bakin.exe with probe> -web <bakin-desktop.exe built for CDP>
//	    [-out %TEMP%\bakin-b13] [-areas a,b,c,d] [-widths 720,980,1280,1920] [-presets sobrio,vidrio,cristal]
//	    [-langs es,en] [-par 3] [-only <regex on area/state>] [-list] [-skip-web] [-skip-native] [-at x,y]
//
// Every run is its own test copy: a fresh BAKIN_HOME under <out>\_run, BAKIN_MUTE=1, the dry
// wallpaper and monitors, the saved network answers (never the network), its own probe port
// (native) and the one CDP port of the web build. At most -par app copies run at once (default
// 3: native runs in parallel, the web build is one copy at a time because its identifier is one
// single-instance). Pairs go to <out>\<area>\<state>-<width>-<preset>-<lang>-{native,web}.png
// plus -diff.png, and <out>\index.json lists every pair with compare.ps1's numbers
// (bakin-compare diff). The web app has no Apariencia presets (it is Vidrio): its picture is taken
// once per state, width and language and hard-linked under each preset's name (no extra space).
//
//	go -C tools/b13shots run . -dump <area/state> -native … -web …
//
// opens that state at 1280 on both sides and prints the ids that are visible (to write steps).
//
//	go -C tools/b13shots run . -split 3 -out <out>
//
// writes <out>\SPLIT.json: the pairs in 3 shares for the reviewers, each screen whole (split.go).
// -scaled 980s150,1280s150 adds those widths at 150 % (only -scaled-presets / -scaled-langs).
package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"
)

var (
	flagNative   = flag.String("native", "", "bakin.exe built with --features probe")
	flagWeb      = flag.String("web", "", "bakin-desktop.exe built for CDP (b13 config)")
	flagOut      = flag.String("out", filepath.Join(os.TempDir(), "bakin-b13"), "where the pairs go (never the repo)")
	flagAreas    = flag.String("areas", "a,b,c,d", "areas: a Música+mini+player · b Descargas, Convertir, hub · c Imágenes, Wallhaven, visor · d Configuración, Apariencia, primer arranque, diálogos, menús, avisos, bandeja")
	flagWidths   = flag.String("widths", "720,980,1280,1920", "window widths")
	flagPresets  = flag.String("presets", "sobrio,vidrio,cristal", "Apariencia presets (native)")
	flagLangs    = flag.String("langs", "es,en", "languages")
	flagPar      = flag.Int("par", 5, "app copies at once (at most 5; 3 when free memory is under 6 GB or a run timed out)")
	flagSkip     = flag.Bool("skip-existing", false, "keep pictures already on disk (not those that failed: -redo-log and _shots.json say which)")
	flagRedoLog  = flag.String("redo-log", "", "a previous run's output: its FAIL lines are taken again with -skip-existing")
	flagOnly     = flag.String("only", "", "regex on <area>/<state>")
	flagList     = flag.Bool("list", false, "list the states and exit")
	flagSkipWeb  = flag.Bool("skip-web", false, "native only")
	flagSkipNat  = flag.Bool("skip-native", false, "web only")
	flagAt       = flag.String("at", "", "where the native windows open, x,y in logical px (default: a second monitor)")
	flagCDPPort  = flag.Int("cdp-port", 9241, "the web build's remote-debugging port (its config)")
	flagDump     = flag.String("dump", "", "print the visible ids of <area>/<state> on both sides")
	flagDiffOnly = flag.Bool("diff-only", false, "only (re)compute the diffs and index.json from the pictures on disk")
	// another display scale, for a part of the matrix: "980s150,1280s150" = 980 and 1280 logical px
	// at 150 % (native: the probe's /dpi, a WM_DPICHANGED to its own window; web: CDP's
	// deviceScaleFactor), only for these presets and languages
	flagSplit         = flag.Int("split", 0, "write <out>\\SPLIT.json: index.json's pairs in N shares that keep each screen whole, and exit")
	flagScaled        = flag.String("scaled", "", "extra widths at another scale, e.g. 980s150,1280s150")
	flagScaledPresets = flag.String("scaled-presets", "vidrio", "presets the -scaled widths are taken in")
	flagScaledLangs   = flag.String("scaled-langs", "es", "languages the -scaled widths are taken in")
)

// scaledFor: the -scaled widths for a preset ("" = the web, any preset) and language.
func scaledFor(preset, lang string) []string {
	if *flagScaled == "" || !inList(*flagScaledLangs, lang) || (preset != "" && !inList(*flagScaledPresets, preset)) {
		return nil
	}
	return strings.Split(*flagScaled, ",")
}

func inList(list, v string) bool {
	for _, x := range strings.Split(list, ",") {
		if x == v {
			return true
		}
	}
	return false
}

var areaNames = map[string]string{
	"a": "a-musica", "b": "b-descargas", "c": "c-imagenes", "d": "d-config",
}

type job struct {
	area   string
	preset string // "" for the web
	lang   string
	web    bool
	states []*state
}

type shot struct {
	Area, State, Preset, Lang string
	Width                     string
	Side                      string
	Path                      string
	Err                       string
}

var (
	shotsMu sync.Mutex
	shots   []shot
)

func record(s shot) {
	if s.Err != "" {
		noteTimeout(fmt.Errorf("%s", s.Err))
	}
	shotsMu.Lock()
	shots = append(shots, s)
	shotsMu.Unlock()
	status := "ok  "
	if s.Err != "" {
		status = "FAIL"
	}
	fmt.Printf("%s %s %s/%s %s %s %s%s\n", status, s.Side, s.Area, s.State, s.Width, s.Preset, s.Lang, map[bool]string{true: " — " + s.Err, false: ""}[s.Err != ""])
}

func main() {
	flag.Parse()
	if *flagPar < 1 || *flagPar > 5 {
		fail("-par must be 1–5 (at most 5 app copies at once)")
	}
	loadSkip()
	out, _ := filepath.Abs(*flagOut)
	if strings.Contains(strings.ToLower(out), `\desktop\backin`) {
		fail("-out must be outside the repo")
	}
	areas := strings.Split(*flagAreas, ",")
	var only *regexp.Regexp
	if *flagOnly != "" {
		only = regexp.MustCompile(*flagOnly)
	}
	sel := map[string][]*state{}
	for _, a := range areas {
		for _, s := range statesFor(a) {
			if only == nil || only.MatchString(a+"/"+s.Name) {
				sel[a] = append(sel[a], s)
			}
		}
	}
	if *flagList {
		n := 0
		for _, a := range areas {
			for _, s := range sel[a] {
				fmt.Printf("%s/%s%s\n", a, s.Name, map[bool]string{true: "  (" + s.Note + ")", false: ""}[s.Note != ""])
				n++
			}
		}
		fmt.Println(n, "states")
		return
	}
	if err := os.MkdirAll(out, 0o755); err != nil {
		fail(err.Error())
	}
	if *flagSplit > 0 {
		writeSplit(out, *flagSplit)
		return
	}
	if *flagDiffOnly {
		loadShots(out)
		writeIndex(out)
		for _, a := range areas {
			list := buildPairs(out, a)
			writePairs(filepath.Join(out, areaNames[a], "index.json"), list)
		}
		return
	}
	for _, exe := range []string{*flagNative, *flagWeb} {
		if exe != "" && isUserInstall(exe) {
			fail("refusing to drive the installed Bakin: " + exe)
		}
	}
	guard := snapshotUserFolders()
	sd, err := seed(out)
	if err != nil {
		fail("seed: " + err.Error())
	}
	at := *flagAt
	if at == "" {
		at = secondMonitor()
	}
	if *flagDump != "" {
		dump(*flagDump, sd, out, at)
		return
	}
	widths := strings.Split(*flagWidths, ",")
	presets := strings.Split(*flagPresets, ",")
	langs := strings.Split(*flagLangs, ",")
	var nativeJobs, webJobs []*job
	for _, a := range areas {
		if len(sel[a]) == 0 {
			continue
		}
		for _, l := range langs {
			if !*flagSkipNat && *flagNative != "" {
				for _, p := range presets {
					nativeJobs = append(nativeJobs, &job{area: a, preset: p, lang: l, states: sel[a]})
				}
			}
			if !*flagSkipWeb && *flagWeb != "" {
				webJobs = append(webJobs, &job{area: a, lang: l, web: true, states: sel[a]})
			}
		}
	}
	start := time.Now()
	// area by area (a's first), so each area's reviewer can start as soon as it is done
	var all []*job
	for _, a := range areas {
		for _, j := range webJobs {
			if j.area == a {
				all = append(all, j)
			}
		}
		for _, j := range nativeJobs {
			if j.area == a {
				all = append(all, j)
			}
		}
	}
	schedule(all, *flagPar, func(j *job, n int) {
		if j.web {
			runWebJob(j, sd, out, widths, n)
		} else {
			runNativeJob(j, sd, out, widths, at, n)
		}
	}, func(area string) { finishArea(out, area, presets) })
	fmt.Printf("captured in %s\n", time.Since(start).Round(time.Second))
	linkPresets(out, presets, "")
	writeIndex(out)
	if bad := guard.changed(); len(bad) > 0 {
		fmt.Println("!!! C484 FAILED: the run touched the user's own folders:")
		for _, b := range bad {
			fmt.Println("!!!  ", b)
		}
		os.Exit(1)
	}
	fmt.Println("C484 ok: the user's Downloads, Music, Pictures and Videos are as they were")
	_ = os.RemoveAll(filepath.Join(out, "_run"))
}

func fail(msg string) {
	fmt.Fprintln(os.Stderr, "b13shots:", msg)
	os.Exit(2)
}

func shotName(out, area, st, width, preset, lang, side string) string {
	return filepath.Join(out, areaNames[area], fmt.Sprintf("%s-%s-%s-%s-%s.png", st, width, preset, lang, side))
}

func height(width string) int {
	if w, _ := splitWidth(width); w == 1920 {
		return 1080
	}
	return 840
}

func baseEnv(home string, sd *seeded, extra map[string]string) []string {
	env := []string{}
	for _, kv := range os.Environ() {
		k := strings.ToUpper(strings.SplitN(kv, "=", 2)[0])
		if strings.HasPrefix(k, "BAKIN_") || k == "WEBVIEW2_USER_DATA_FOLDER" || k == "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS" {
			continue
		}
		env = append(env, kv)
	}
	m := map[string]string{
		// native windows go off every monitor once their probe is up (QA C730): any width, any monitors
		"BAKIN_PROBE_OFFSCREEN": "1",
		"BAKIN_HOME":            home, "BAKIN_MUTE": "1", "BAKIN_NO_ANIM": "1", "BAKIN_LAN_LOOPBACK": "1",
		"BAKIN_DRY_WALLPAPER": "1", "BAKIN_DRY_MONITORS": "1920x1080,1080x1920",
		"BAKIN_FAKE_BIN": filepath.Join(home, "_papelera"), "BAKIN_NET_FIXTURES": sd.Fixtures,
		"BAKIN_FAKE_YTMUSIC": sd.FakeCat, "BAKIN_FAKE_SPOTIFY": sd.FakeSpotify, "BAKIN_FAKE_ANALYZE": sd.FakeAnalyze,
		"BAKIN_FAKE_PICK": filepath.Join(home, "_elegida"),
	}
	for k, v := range extra {
		m[k] = v
	}
	keys := make([]string, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		if m[k] != "" {
			env = append(env, k+"="+m[k])
		}
	}
	return env
}

// ------------------------------------------------------------------ native runs

func runNativeJob(j *job, sd *seeded, out string, widths []string, at string, n int) {
	run := filepath.Join(out, "_run", fmt.Sprintf("n%d-%s-%s-%s", n, j.area, j.preset, j.lang))
	logPath := filepath.Join(out, "_logs", fmt.Sprintf("native-%s-%s-%s.txt", j.area, j.preset, j.lang))
	_ = os.MkdirAll(filepath.Dir(logPath), 0o755)
	_ = os.MkdirAll(filepath.Join(out, areaNames[j.area]), 0o755)
	xy := strings.Split(at, ",")
	for _, st := range j.states {
		if st.WebOnly {
			continue
		}
		ws := append(append([]string{}, widths...), scaledFor(j.preset, j.lang)...)
		if st.Mini {
			ws = []string{"mini"}
		}
		for _, w := range ws {
			dest := shotName(out, j.area, st.Name, w, j.preset, j.lang, "native")
			if skip("native", j.area, st.Name, w, j.preset, j.lang, dest) {
				record(shot{j.area, st.Name, j.preset, j.lang, w, "native", dest, ""})
				continue
			}
			_ = os.Remove(dest)
			err := nativeShot(st, sd, run, j.preset, j.lang, w, xy, logPath, dest)
			if fileExists(dest) {
				_ = recompress(dest)
			}
			if err != nil && fileExists(dest) {
				record(shot{j.area, st.Name, j.preset, j.lang, w, "native", dest, err.Error()})
			} else if err != nil {
				record(shot{j.area, st.Name, j.preset, j.lang, w, "native", "", err.Error()})
			} else {
				record(shot{j.area, st.Name, j.preset, j.lang, w, "native", dest, ""})
			}
		}
	}
	_ = os.RemoveAll(run)
}

func nativeShot(st *state, sd *seeded, run, preset, lang, width string, xy []string, logPath, dest string) error {
	home := filepath.Join(run, "home")
	// a warm copy: the index and thumbnail caches stay between launches, everything else is new
	lib := sd.lib(st)
	if lib == "own" {
		_ = os.RemoveAll(filepath.Join(run, "_lib"))
		l, err := ownLib(run, sd)
		if err != nil {
			return err
		}
		lib = l
	}
	if err := resetHome(home, lib, lang, preset, st.FirstRun); err != nil {
		return err
	}
	extra := map[string]string{"BAKIN_PROBE": "1", "BAKIN_SAMPLE": "0", "BAKIN_QUEUE": "rust",
		"BAKIN_FAKE_WALLHAVEN": sd.FakeWhNative, "BAKIN_FAKE_YTDLP": os.Getenv("B13_FAKE_YTDLP")}
	if st.FirstRun {
		extra["BAKIN_WELCOME"] = "1"
	}
	for k, v := range st.Env {
		extra[k] = strings.ReplaceAll(v, "{{feed}}", feedURL)
	}
	args := []string{"--at", xy[0], xy[1]}
	wi, scale := splitWidth(width)
	if st.Mini {
		args = append([]string{"--mini", "--music", filepath.Join(sd.Lib, "Música")}, args...)
	} else {
		args = append(args, "--size", strconv.Itoa(wi), strconv.Itoa(height(width)))
	}
	a, err := launchNative(*flagNative, home, baseEnv(home, sd, extra), args, logPath)
	if err != nil {
		return err
	}
	defer a.quit()
	if scale != 100 && !st.Mini {
		// the window told its monitor is at that scale, then the same logical size again
		if _, err := a.call("POST", "/dpi", map[string]any{"dpi": 96 * scale / 100}); err != nil {
			return err
		}
		if _, err := a.call("POST", "/resize", map[string]any{"w": wi, "h": height(width)}); err != nil {
			return err
		}
	}
	time.Sleep(time.Duration(400+st.Settle) * time.Millisecond)
	var stepErr []string
	for _, s := range st.steps() {
		if s.side == "w" {
			continue
		}
		if err := a.run(s); err != nil {
			stepErr = append(stepErr, s.raw+": "+err.Error())
			if !s.optional {
				break
			}
		}
		if !st.Instant {
			time.Sleep(120 * time.Millisecond)
		}
	}
	if !st.Instant {
		time.Sleep(time.Duration(500+st.Settle) * time.Millisecond)
	}
	if err := a.screenshot(dest); err != nil {
		return err
	}
	if len(stepErr) > 0 {
		return fmt.Errorf("captura tomada, pero: %s", strings.Join(stepErr, " · "))
	}
	return nil
}

// resetHome keeps cache/ (the index, thumbnails, colours) and writes the rest new.
func resetHome(home string, lib string, lang, preset string, firstRun bool) error {
	if firstRun {
		return copyHome(home, lib, lang, preset, true)
	}
	if _, err := os.Stat(home); err != nil {
		return copyHome(home, lib, lang, preset, false)
	}
	entries, _ := os.ReadDir(home)
	for _, e := range entries {
		if e.Name() == "cache" || e.Name() == "thumbs" {
			continue
		}
		if err := os.RemoveAll(filepath.Join(home, e.Name())); err != nil {
			return err
		}
	}
	tmp := home + ".new"
	if err := copyHome(tmp, lib, lang, preset, false); err != nil {
		return err
	}
	defer os.RemoveAll(tmp)
	for _, f := range []string{"ui-settings.json", "ui-state.json"} {
		b, err := os.ReadFile(filepath.Join(tmp, f))
		if err != nil {
			return err
		}
		if err := os.WriteFile(filepath.Join(home, f), b, 0o644); err != nil {
			return err
		}
	}
	return nil
}

// ------------------------------------------------------------------ web runs

func webEnv(home string, sd *seeded) []string {
	return baseEnv(home, sd, map[string]string{
		"BAKIN_FAKE_ENGINE": "1", "BAKIN_FAKE_WALLHAVEN": sd.FakeWhWeb,
		"WEBVIEW2_USER_DATA_FOLDER": filepath.Join(home, "_wv2"),
	})
}

func runWebJob(j *job, sd *seeded, out string, widths []string, n int) {
	run := filepath.Join(out, "_run", fmt.Sprintf("w%d-%s-%s", n, j.area, j.lang))
	logPath := filepath.Join(out, "_logs", fmt.Sprintf("web-%s-%s.txt", j.area, j.lang))
	_ = os.MkdirAll(filepath.Dir(logPath), 0o755)
	_ = os.MkdirAll(filepath.Join(out, areaNames[j.area]), 0o755)
	// one copy per kind of data folder: the library, an empty one, a brand-new one (first run)
	var normal, empty, first, own []*state
	for _, st := range j.states {
		switch {
		case st.NativeOnly:
		case st.FirstRun:
			first = append(first, st)
		case st.OwnLib:
			own = append(own, st)
		case sd.lib(st) == sd.Empty:
			empty = append(empty, st)
		default:
			normal = append(normal, st)
		}
	}
	for gi, group := range [][]*state{normal, empty, first, own} {
		if len(group) == 0 {
			continue
		}
		home := filepath.Join(run, fmt.Sprintf("home%d", gi))
		lib := sd.lib(group[0])
		if lib == "own" {
			_ = os.MkdirAll(run, 0o755)
			l, err := ownLib(filepath.Join(run, fmt.Sprintf("lib%d", gi)), sd)
			if err != nil {
				for _, st := range group {
					record(shot{j.area, st.Name, "web", j.lang, "*", "web", "", err.Error()})
				}
				continue
			}
			lib = l
		}
		if err := copyHome(home, lib, j.lang, "", group[0].FirstRun); err != nil {
			for _, st := range group {
				record(shot{j.area, st.Name, "web", j.lang, "*", "web", "", err.Error()})
			}
			continue
		}
		webSession(j, group, sd, home, out, widths, logPath)
	}
	// WebView2 lets go of its folder a few seconds after the copy ends
	for i := 0; i < 20; i++ {
		if os.RemoveAll(run) == nil {
			break
		}
		time.Sleep(time.Second)
	}
}

func webSession(j *job, group []*state, sd *seeded, home, out string, widths []string, logPath string) {
	failAll := func(err error) {
		for _, st := range group {
			record(shot{j.area, st.Name, "web", j.lang, "*", "web", "", err.Error()})
		}
	}
	var (
		app     *webApp
		c       *cdp
		restore string
	)
	// open: the web copy up, its page connected, in the job's language; again after the copy
	// went away (a state that crashed it costs only its own pictures, not the rest of the group)
	open := func() error {
		var err error
		if app, err = launchWeb(*flagWeb, webEnv(home, sd), *flagCDPPort, logPath); err != nil {
			return err
		}
		if c, err = app.page("tauri.localhost", "mini.html", 60*time.Second); err != nil {
			return err
		}
		_, _ = c.send("Runtime.enable", nil)
		if err := c.ready("", 60*time.Second); err != nil {
			return err
		}
		// the engine up (the first call starts it)
		for i := 0; i < 60; i++ {
			if _, err := c.eval(`window.__TAURI__.core.invoke('engine_call', { method: 'media_settings', params: {} })`); err == nil {
				break
			}
			time.Sleep(time.Second)
		}
		if !group[0].FirstRun {
			_, _ = c.eval(fmt.Sprintf(`(async () => { await window.__TAURI__.core.invoke('engine_call', { method: 'settings_set', params: { changes: { lang: '%s' } } }); try { localStorage.setItem('bakin.lang', '%s'); localStorage.setItem('bakin.seenVersion', '9.9.9'); localStorage.setItem('bakin.view', 'music'); } catch {} })()`, j.lang, j.lang))
		}
		_, _ = c.send("Page.reload", map[string]any{"ignoreCache": false})
		if err := c.ready(j.lang, 60*time.Second); err != nil && !group[0].FirstRun {
			return err
		}
		time.Sleep(2 * time.Second) // the library's first answer
		baseline, _ := c.eval(`JSON.stringify(Object.fromEntries(Object.keys(localStorage).map((k) => [k, localStorage.getItem(k)])))`)
		restore = fmt.Sprintf(`(() => { const b = JSON.parse(%s); localStorage.clear(); for (const [k, v] of Object.entries(b)) localStorage.setItem(k, v); })()`, string(baseline))
		return nil
	}
	shut := func() {
		if c != nil {
			c.close()
		}
		if app != nil {
			app.kill()
		}
		c, app = nil, nil
	}
	defer func() { shut() }()
	if err := open(); err != nil {
		failAll(err)
		return
	}
	for _, st := range group {
		ws := append(append([]string{}, widths...), scaledFor("", j.lang)...)
		if st.Mini {
			ws = []string{"mini"}
		}
		for _, w := range ws {
			dest := shotName(out, j.area, st.Name, w, "web", j.lang, "web")
			if skip("web", j.area, st.Name, w, "web", j.lang, dest) {
				record(shot{j.area, st.Name, "web", j.lang, w, "web", dest, ""})
				continue
			}
			_ = os.Remove(dest)
			if c == nil {
				if err := open(); err != nil {
					record(shot{j.area, st.Name, "web", j.lang, w, "web", "", "la copia web no volvió: " + err.Error()})
					shut()
					continue
				}
			}
			err := webShot(app, c, st, w, j.lang, restore, dest)
			if err != nil && lostWeb(err) {
				fmt.Printf("note: the web copy went away at %s/%s %s %s: starting it again\n", j.area, st.Name, w, j.lang)
				shut()
				time.Sleep(3 * time.Second)
			}
			if fileExists(dest) {
				_ = recompress(dest)
			}
			if err != nil && !fileExists(dest) {
				record(shot{j.area, st.Name, "web", j.lang, w, "web", "", err.Error()})
			} else if err != nil {
				record(shot{j.area, st.Name, "web", j.lang, w, "web", dest, err.Error()})
			} else {
				record(shot{j.area, st.Name, "web", j.lang, w, "web", dest, ""})
			}
		}
	}
}

func webShot(app *webApp, c *cdp, st *state, width, lang, restore, dest string) error {
	_, _ = c.eval(restore)
	_ = c.mouse("mouseMoved", 1, 1, "none", 0)
	if !st.Mini {
		wi, scale := splitWidth(width)
		if err := c.viewport(wi, height(width), float64(scale)/100); err != nil {
			return err
		}
	} else {
		_ = c.viewport(1280, 840, 1)
	}
	_, _ = c.send("Page.reload", map[string]any{"ignoreCache": false})
	readyLang := lang
	if st.FirstRun {
		readyLang = ""
	}
	if err := c.ready(readyLang, 30*time.Second); err != nil {
		return err
	}
	time.Sleep(time.Duration(900+st.Settle) * time.Millisecond)
	var stepErr []string
	for _, s := range st.steps() {
		if s.side == "n" {
			continue
		}
		if err := c.run(s); err != nil {
			stepErr = append(stepErr, s.raw+": "+err.Error())
			if !s.optional {
				break
			}
		}
	}
	time.Sleep(time.Duration(500+st.Settle) * time.Millisecond)
	if st.Mini {
		m, err := app.page("mini.html", "", 10*time.Second)
		if err != nil {
			return err
		}
		defer m.close()
		for _, s := range st.miniSteps() {
			if err := m.run(s); err != nil {
				stepErr = append(stepErr, "mini "+s.raw+": "+err.Error())
			}
		}
		if !st.Instant {
			time.Sleep(600 * time.Millisecond)
		}
		if err := m.screenshot(dest); err != nil {
			return err
		}
		_, _ = m.eval(`window.__TAURI__.core.invoke('mini_close').catch(() => {})`)
		_, _ = c.eval(`window.__TAURI__.core.invoke('mini_close').catch(() => {})`)
	} else if err := c.screenshot(dest); err != nil {
		return err
	}
	// leave nothing open for the next state: Esc a few times, then the reload does the rest
	_ = c.key("escape escape")
	if len(stepErr) > 0 {
		return fmt.Errorf("captura tomada, pero: %s", strings.Join(stepErr, " · "))
	}
	return nil
}

// lostWeb: the web copy (or its page) went away.
func lostWeb(err error) bool {
	s := err.Error()
	return strings.Contains(s, "conexión se cerró") || strings.Contains(s, "wsasend") || strings.Contains(s, "se cerró") || strings.Contains(s, "connection")
}

func fileExists(p string) bool { _, err := os.Stat(p); return err == nil }

// ------------------------------------------------------------------ the index

// linkPresets: the web picture of a state, width and language under every preset's name (hard
// links: no extra space); area "" = all.
func linkPresets(out string, presets []string, area string) {
	shotsMu.Lock()
	defer shotsMu.Unlock()
	var extra []shot
	for _, s := range shots {
		if s.Side != "web" || s.Path == "" || s.Preset != "web" || (area != "" && s.Area != area) {
			continue
		}
		for _, p := range presets {
			if _, sc := splitWidth(s.Width); sc != 100 && !inList(*flagScaledPresets, p) {
				continue
			}
			dest := shotName(out, s.Area, s.State, s.Width, p, s.Lang, "web")
			_ = os.Remove(dest)
			if err := os.Link(s.Path, dest); err != nil {
				continue
			}
			c := s
			c.Preset, c.Path = p, dest
			extra = append(extra, c)
		}
		_ = os.Remove(s.Path)
	}
	kept := shots[:0]
	for _, s := range shots {
		if !(s.Side == "web" && s.Preset == "web" && (area == "" || s.Area == area)) {
			kept = append(kept, s)
		}
	}
	shots = append(kept, extra...)
}

type pair struct {
	Area      string `json:"area"`
	State     string `json:"state"`
	Width     string `json:"width"`
	Preset    string `json:"preset"`
	Lang      string `json:"lang"`
	Native    string `json:"native,omitempty"`
	Web       string `json:"web,omitempty"`
	DiffImage string `json:"diff,omitempty"`
	*Diff
	NativeErr string `json:"native_error,omitempty"`
	WebErr    string `json:"web_error,omitempty"`
	Note      string `json:"note,omitempty"`
}

type savedShot struct{ Area, State, Preset, Lang, Width, Side, Path, Err string }

// mergeShots: a later run (-only, -widths, -skip-existing…) replaces its own pictures and keeps
// the others (<out>\_shots.json keeps every picture's step errors between runs).
func mergeShots(out string) {
	shotsMu.Lock()
	defer shotsMu.Unlock()
	var prev []savedShot
	if b, err := os.ReadFile(filepath.Join(out, "_shots.json")); err == nil {
		_ = json.Unmarshal(b, &prev)
	}
	seen := map[string]bool{}
	for _, s := range shots {
		seen[s.Area+"|"+s.State+"|"+s.Preset+"|"+s.Lang+"|"+s.Width+"|"+s.Side] = true
	}
	for _, p := range prev {
		if !seen[p.Area+"|"+p.State+"|"+p.Preset+"|"+p.Lang+"|"+p.Width+"|"+p.Side] {
			shots = append(shots, shot{p.Area, p.State, p.Preset, p.Lang, p.Width, p.Side, p.Path, p.Err})
		}
	}
	all := make([]savedShot, 0, len(shots))
	for _, s := range shots {
		all = append(all, savedShot{s.Area, s.State, s.Preset, s.Lang, s.Width, s.Side, s.Path, s.Err})
	}
	b, _ := json.Marshal(all)
	_ = os.WriteFile(filepath.Join(out, "_shots.json"), b, 0o644)
}

var (
	diffMu    sync.Mutex
	diffCache = map[string]Diff{}
)

// buildPairs: the pairs of an area ("" = all) with their diffs (each computed once).
func buildPairs(out, area string) []*pair {
	type key struct{ a, s, w, p, l string }
	m := map[key]*pair{}
	var keys []key
	shotsMu.Lock()
	list0 := append([]shot{}, shots...)
	shotsMu.Unlock()
	for _, s := range list0 {
		if area != "" && s.Area != area || s.Preset == "web" {
			continue
		}
		k := key{s.Area, s.State, s.Width, s.Preset, s.Lang}
		p := m[k]
		if p == nil {
			p = &pair{Area: areaNames[s.Area], State: s.State, Width: s.Width, Preset: s.Preset, Lang: s.Lang}
			if st := findState(s.Area, s.State); st != nil {
				p.Note = st.Note
			}
			m[k] = p
			keys = append(keys, k)
		}
		rel := func(x string) string { r, _ := filepath.Rel(out, x); return r }
		if s.Side == "native" {
			if s.Path != "" {
				p.Native = rel(s.Path)
			}
			p.NativeErr = s.Err
		} else {
			if s.Path != "" {
				p.Web = rel(s.Path)
			}
			p.WebErr = s.Err
		}
	}
	sort.Slice(keys, func(i, j int) bool {
		a, b := keys[i], keys[j]
		return a.a+a.s+a.w+a.p+a.l < b.a+b.s+b.w+b.p+b.l
	})
	sem := make(chan struct{}, 6)
	var wg sync.WaitGroup
	for _, k := range keys {
		p := m[k]
		if p.Native == "" || p.Web == "" {
			continue
		}
		wg.Add(1)
		go func(p *pair) {
			defer wg.Done()
			d := strings.TrimSuffix(p.Native, "-native.png") + "-diff.png"
			diffMu.Lock()
			c, ok := diffCache[p.Native]
			diffMu.Unlock()
			if ok {
				p.DiffImage, p.Diff = d, &c
				return
			}
			sem <- struct{}{}
			defer func() { <-sem }()
			r, err := diffPair(filepath.Join(out, p.Native), filepath.Join(out, p.Web), filepath.Join(out, d))
			if err != nil {
				p.NativeErr += " (diff: " + err.Error() + ")"
				return
			}
			diffMu.Lock()
			diffCache[p.Native] = r
			diffMu.Unlock()
			p.DiffImage, p.Diff = d, &r
		}(p)
	}
	wg.Wait()
	list := make([]*pair, 0, len(keys))
	for _, k := range keys {
		list = append(list, m[k])
	}
	return list
}

func writePairs(path string, list []*pair) {
	b, _ := json.MarshalIndent(map[string]any{
		"generated": time.Now().Format(time.RFC3339),
		"about":     "B13: native (probe, PrintWindow) vs web (Tauri over CDP) at the same viewport; generated library only. diff = compare.ps1's numbers (bakin-compare diff): different_pct (a channel > 24 apart, where something is drawn), different_1px_pct (no pixel of that colour within 1 px), mean_diff. The web app has no Apariencia presets: its picture is Vidrio, the same file under each preset. Paths are relative to the capture root (the folder with the area folders).",
		"pairs":     list,
	}, "", " ")
	_ = os.WriteFile(path, b, 0o644)
}

func writeIndex(out string) {
	mergeShots(out)
	list := buildPairs(out, "")
	writePairs(filepath.Join(out, "index.json"), list)
	summary(out, list)
}

// summary prints per-area counts and the worst pairs (by different_1px_pct).
func summary(out string, list []*pair) {
	byArea := map[string][]*pair{}
	for _, p := range list {
		byArea[p.Area] = append(byArea[p.Area], p)
	}
	areas := make([]string, 0, len(byArea))
	for a := range byArea {
		areas = append(areas, a)
	}
	sort.Strings(areas)
	for _, a := range areas {
		ps := byArea[a]
		var both, nat, web int
		for _, p := range ps {
			if p.Diff != nil {
				both++
			}
			if p.Native != "" {
				nat++
			}
			if p.Web != "" {
				web++
			}
		}
		fmt.Printf("%s: %d pairs with both sides (%d native, %d web pictures; %d entries)\n", a, both, nat, web, len(ps))
		sorted := append([]*pair{}, ps...)
		sort.Slice(sorted, func(i, j int) bool {
			di, dj := -1.0, -1.0
			if sorted[i].Diff != nil {
				di = sorted[i].Different1pxPct
			}
			if sorted[j].Diff != nil {
				dj = sorted[j].Different1pxPct
			}
			return di > dj
		})
		for i := 0; i < len(sorted) && i < 5 && sorted[i].Diff != nil; i++ {
			p := sorted[i]
			fmt.Printf("   %5.1f %% (±1 px %5.1f %%)  %s %s %s %s\n", p.DifferentPct, p.Different1pxPct, p.State, p.Width, p.Preset, p.Lang)
		}
	}
}

// loadShots rebuilds the list from the files on disk (-diff-only).
func loadShots(out string) {
	re := regexp.MustCompile(`^(.+)-(\d+(?:s\d+)?|mini)-([a-z]+)-(es|en)-(native|web)\.png$`)
	for a, dir := range areaNames {
		entries, _ := os.ReadDir(filepath.Join(out, dir))
		for _, e := range entries {
			m := re.FindStringSubmatch(e.Name())
			if m == nil {
				continue
			}
			shots = append(shots, shot{a, m[1], m[3], m[4], m[2], m[5], filepath.Join(out, dir, e.Name()), ""})
		}
	}
}

// ------------------------------------------------------------------ helpers

func isUserInstall(exe string) bool {
	p := strings.ToLower(filepath.Clean(exe))
	local := strings.ToLower(filepath.Join(os.Getenv("LOCALAPPDATA"), "Programs", "Bakin"))
	return strings.HasPrefix(p, `c:\bakin\`) || strings.HasPrefix(p, local+`\`)
}

func secondMonitor() string {
	out, err := exec.Command("powershell.exe", "-NoProfile", "-Command",
		`Add-Type -AssemblyName System.Windows.Forms; $s = [System.Windows.Forms.Screen]::AllScreens; $m = ($s | Where-Object { -not $_.Primary } | Select-Object -First 1); if (-not $m) { $m = $s[0] }; "$($m.WorkingArea.X + 20),$($m.WorkingArea.Y + 40)"`).Output()
	if err != nil {
		return "20,40"
	}
	return strings.TrimSpace(string(out))
}

func dump(which string, sd *seeded, out, at string) {
	parts := strings.SplitN(which, "/", 2)
	st := findState(parts[0], parts[1])
	if st == nil {
		fail("no such state " + which)
	}
	run := filepath.Join(out, "_run", "dump")
	if *flagNative != "" && !st.WebOnly {
		home := filepath.Join(run, "nhome")
		lib := sd.lib(st)
		if lib == "own" {
			lib, _ = ownLib(run, sd)
		}
		_ = resetHome(home, lib, "es", "vidrio", st.FirstRun)
		extra := map[string]string{"BAKIN_PROBE": "1", "BAKIN_SAMPLE": "0", "BAKIN_QUEUE": "rust", "BAKIN_FAKE_WALLHAVEN": sd.FakeWhNative, "BAKIN_FAKE_YTDLP": os.Getenv("B13_FAKE_YTDLP")}
		if st.FirstRun {
			extra["BAKIN_WELCOME"] = "1"
		}
		for k, v := range st.Env {
			extra[k] = v
		}
		xy := strings.Split(at, ",")
		args := []string{"--at", xy[0], xy[1], "--size", "1280", "840"}
		if st.Mini {
			args = []string{"--mini", "--music", filepath.Join(sd.Lib, "Música"), "--at", xy[0], xy[1]}
		}
		a, err := launchNative(*flagNative, home, baseEnv(home, sd, extra), args, filepath.Join(run, "native.txt"))
		if err != nil {
			fmt.Println("native:", err)
		} else {
			time.Sleep(time.Duration(400+st.Settle) * time.Millisecond)
			for _, s := range st.steps() {
				if s.side == "w" {
					continue
				}
				if err := a.run(s); err != nil {
					fmt.Println("native step", s.raw, "→", err)
				}
				time.Sleep(120 * time.Millisecond)
			}
			time.Sleep(800 * time.Millisecond)
			t, _ := a.tree()
			var ids []string
			for _, n := range t.Nodes {
				if n.Visible {
					ids = append(ids, fmt.Sprintf("%s[%s%s]", n.ID, n.Role, map[bool]string{true: ",off", false: ""}[!n.Enabled]))
				}
			}
			fmt.Println("NATIVE:", strings.Join(ids, " "))
			_ = a.screenshot(filepath.Join(out, "_dump-native.png"))
			a.quit()
		}
	}
	if *flagWeb != "" && !st.NativeOnly {
		home := filepath.Join(run, "whome")
		lib := sd.lib(st)
		if lib == "own" {
			lib, _ = ownLib(filepath.Join(run, "w"), sd)
		}
		_ = copyHome(home, lib, "es", "", st.FirstRun)
		app, err := launchWeb(*flagWeb, webEnv(home, sd), *flagCDPPort, filepath.Join(run, "web.txt"))
		if err != nil {
			fmt.Println("web:", err)
			return
		}
		defer app.kill()
		c, err := app.page("tauri.localhost", "mini.html", 60*time.Second)
		if err != nil {
			fmt.Println("web:", err)
			return
		}
		_ = c.ready("", 60*time.Second)
		_, _ = c.eval(`localStorage.setItem('bakin.view', 'music'); localStorage.setItem('bakin.seenVersion', '9.9.9')`)
		_, _ = c.send("Page.reload", nil)
		_ = c.ready("", 60*time.Second)
		_ = c.viewport(1280, 840, 1)
		time.Sleep(2 * time.Second)
		for _, s := range st.steps() {
			if s.side == "n" {
				continue
			}
			if err := c.run(s); err != nil {
				fmt.Println("web step", s.raw, "→", err)
			}
		}
		time.Sleep(800 * time.Millisecond)
		r, _ := c.eval(`[...document.querySelectorAll('[id]')].filter((e) => { const b = e.getBoundingClientRect(); return b.width > 0 && b.height > 0 && getComputedStyle(e).visibility !== 'hidden'; }).map((e) => e.id).join(' ')`)
		fmt.Println("WEB:", string(r))
		_ = c.screenshot(filepath.Join(out, "_dump-web.png"))
		c.close()
	}
}
