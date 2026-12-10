package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"
)

// A Bakin test copy driven over its probe (packaging/ui-smoke.mjs' native client, in Go).
type copyRun struct {
	home  string
	port  int
	token string
	pid   int
}

func readProbe(home string) (copyRun, error) {
	var p struct {
		Port  int    `json:"port"`
		Token string `json:"token"`
		Pid   int    `json:"pid"`
	}
	b, err := os.ReadFile(filepath.Join(home, "probe.json"))
	if err != nil {
		return copyRun{}, err
	}
	if err := json.Unmarshal(b, &p); err != nil {
		return copyRun{}, err
	}
	return copyRun{home: home, port: p.Port, token: p.Token, pid: p.Pid}, nil
}

// waitProbe waits for a probe.json from a process other than `not`.
func waitProbe(home string, not int, limit time.Duration) (copyRun, error) {
	end := time.Now().Add(limit)
	for time.Now().Before(end) {
		if c, err := readProbe(home); err == nil && c.pid != not && c.pid != 0 {
			if _, err := c.sys("app_info", nil); err == nil {
				return c, nil
			}
		}
		time.Sleep(200 * time.Millisecond)
	}
	return copyRun{}, errf("no Bakin answered in %s", limit)
}

func (c copyRun) post(path string, body any) (map[string]any, error) {
	b, _ := json.Marshal(body)
	req, _ := http.NewRequest("POST", fmt.Sprintf("http://127.0.0.1:%d%s", c.port, path), bytes.NewReader(b))
	req.Header.Set("Authorization", "Bearer "+c.token)
	req.Header.Set("Content-Type", "application/json")
	cl := &http.Client{Timeout: 60 * time.Second}
	res, err := cl.Do(req)
	if err != nil {
		return nil, err
	}
	defer res.Body.Close()
	raw, _ := io.ReadAll(res.Body)
	var v map[string]any
	json.Unmarshal(raw, &v)
	if res.StatusCode != 200 {
		return v, errf("%s: %d %s", path, res.StatusCode, strings.TrimSpace(string(raw)))
	}
	return v, nil
}

func (c copyRun) sys(method string, params map[string]any) (map[string]any, error) {
	if params == nil {
		params = map[string]any{}
	}
	v, err := c.post("/system", map[string]any{"method": method, "params": params})
	if err != nil {
		return nil, err
	}
	r, _ := v["result"].(map[string]any)
	return r, nil
}

func hash(path string) string {
	b, err := os.ReadFile(path)
	if err != nil {
		return "missing"
	}
	s := sha256.Sum256(b)
	return fmt.Sprintf("%x", s[:8])
}

func selfCheck(exe string) (string, error) {
	out, err := exec.Command(exe, "--self-check").Output()
	if err != nil {
		return "", err
	}
	var v struct{ Version string }
	if err := json.Unmarshal(bytes.TrimSpace(out), &v); err != nil || v.Version == "" {
		return "", errf("%s --self-check: %q", exe, out)
	}
	return v.Version, nil
}

func copyFile(from, to string) error {
	b, err := os.ReadFile(from)
	if err != nil {
		return err
	}
	os.MkdirAll(filepath.Dir(to), 0o755)
	return os.WriteFile(to, b, 0o755)
}

// stopAll ends every process running from under dir (the copies, the helper), whatever state.
func stopAll(dir string) {
	ps := fmt.Sprintf(`Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith('%s', 'OrdinalIgnoreCase') } | Stop-Process -Force -ErrorAction SilentlyContinue`, strings.ReplaceAll(dir, "'", "''"))
	exec.Command("powershell.exe", "-NoProfile", "-Command", ps).Run()
}

type scenario struct {
	name string
	// what the feed serves as the package (bytes), and whether it's signed over other bytes
	pkg      []byte
	signOver []byte
	env      []string
	noZip    bool // the feed has only the 0.x installer
	run      func(c copyRun, app string, s *server) error
}

func e2e(args []string) error {
	fs := flag.NewFlagSet("e2e", flag.ExitOnError)
	oldExe := fs.String("old", "", "the old native build (with --features probe)")
	newExe := fs.String("new", "", "the newer native build (with --features probe)")
	workF := fs.String("work", "", "work folder (default: a new temp folder, removed after)")
	only := fs.String("only", "", "run only the scenarios whose name contains this")
	fs.Parse(args)
	if *oldExe == "" || *newExe == "" {
		return errf("-old and -new are required")
	}
	oldV, err := selfCheck(*oldExe)
	if err != nil {
		return err
	}
	newV, err := selfCheck(*newExe)
	if err != nil {
		return err
	}
	if oldV == newV {
		return errf("both builds say %s: build the new one with another BAKIN_VERSION", oldV)
	}
	work := *workF
	if work == "" {
		work, err = os.MkdirTemp("", "bakin-update-test-")
		if err != nil {
			return err
		}
		defer os.RemoveAll(work)
	}
	defer stopAll(work)
	fmt.Printf("update test: %s → %s in %s\n", oldV, newV, work)

	k, err := newKey()
	if err != nil {
		return err
	}
	newBytes, err := os.ReadFile(*newExe)
	if err != nil {
		return err
	}
	good, err := makeZip(map[string][]byte{"bakin.exe": newBytes, "resources/notes.txt": []byte(newV)}, []string{"bakin.exe", "resources/notes.txt"})
	if err != nil {
		return err
	}
	tampered := append([]byte(nil), good...)
	tampered[len(tampered)/2] ^= 0xff

	failures := 0
	check := func(name string, err error) {
		if err != nil {
			failures++
			fmt.Printf("FAIL %s — %v\n", name, err)
		} else {
			fmt.Printf("ok   %s\n", name)
		}
	}

	scenarios := []scenario{
		{
			name: "C361 un paquete alterado se rechaza y Bakin sigue igual",
			pkg:  tampered, signOver: good,
			run: func(c copyRun, app string, s *server) error {
				before := hash(filepath.Join(app, "bakin.exe"))
				st, err := c.sys("update_check_wait", nil)
				if err != nil {
					return err
				}
				if st["state"] != "failed" || !strings.Contains(fmt.Sprint(st["message"]), "no es de Bakin") {
					return errf("estado: %v", st)
				}
				if _, err := c.sys("update_install", nil); err == nil {
					return errf("instaló algo sin nada listo")
				}
				if hash(filepath.Join(app, "bakin.exe")) != before {
					return errf("cambió el exe")
				}
				ents, _ := os.ReadDir(filepath.Join(c.home, "updates"))
				for _, e := range ents {
					if strings.HasSuffix(e.Name(), ".zip") || strings.HasSuffix(e.Name(), ".part") {
						return errf("quedó %s", e.Name())
					}
				}
				return nil
			},
		},
		{
			name: "C362 una versión nueva que no abre vuelve sola a la anterior y lo dice",
			pkg:  good, signOver: good,
			env: []string{"BAKIN_UPDATE_SIMULATE_NO_START=1"},
			run: func(c copyRun, app string, s *server) error {
				before := hash(filepath.Join(app, "bakin.exe"))
				st, err := c.sys("update_check_wait", nil)
				if err != nil {
					return err
				}
				if st["state"] != "ready" || st["version"] != newV {
					return errf("no quedó lista: %v", st)
				}
				if r, err := c.sys("update_install", map[string]any{"confirm_music": true}); err != nil && !strings.Contains(err.Error(), "EOF") {
					return errf("instalar: %v %v", r, err)
				}
				back, err := waitProbe(c.home, c.pid, 150*time.Second)
				if err != nil {
					return errf("no volvió la anterior: %v", err)
				}
				info, _ := back.sys("app_info", nil)
				if info["version"] != oldV {
					return errf("abrió la %v", info["version"])
				}
				if hash(filepath.Join(app, "bakin.exe")) != before {
					return errf("el exe no es el de antes")
				}
				if _, err := os.Stat(filepath.Join(app, ".bakin-update")); err == nil {
					return errf("quedó .bakin-update")
				}
				notes, _ := back.post("/system", map[string]any{"method": "notices"})
				if !strings.Contains(fmt.Sprint(notes["result"]), "no arrancó") {
					return errf("no lo dijo: %v", notes)
				}
				st, _ = back.sys("update_status", nil)
				if !strings.Contains(fmt.Sprint(st["failed"]), newV) {
					return errf("no la anotó como fallida: %v", st)
				}
				back.post("/quit", map[string]any{})
				return nil
			},
		},
		{
			name: "C363/C366 con música pregunta; con el OK se reinicia en la nueva",
			pkg:  good, signOver: good,
			run: func(c copyRun, app string, s *server) error {
				c.post("/resize", map[string]any{"w": 1280, "h": 840})
				c.post("/invoke", map[string]any{"id": "mv-songs"})
				c.post("/invoke", map[string]any{"id": "mus-play"})
				st, err := c.sys("update_check_wait", nil)
				if err != nil {
					return err
				}
				if st["state"] != "ready" {
					return errf("no quedó lista: %v", st)
				}
				if st["music"] != true {
					return errf("no estaba sonando: %v", st)
				}
				r, err := c.sys("update_install", nil)
				if err != nil || r["needs_confirm"] != "music" {
					return errf("con música no preguntó: %v %v", r, err)
				}
				time.Sleep(500 * time.Millisecond)
				if info, err := c.sys("app_info", nil); err != nil || info["version"] != oldV {
					return errf("se cerró sin el OK")
				}
				c.sys("update_install", map[string]any{"confirm_music": true})
				nw, err := waitProbe(c.home, c.pid, 150*time.Second)
				if err != nil {
					return errf("no abrió la nueva: %v", err)
				}
				info, _ := nw.sys("app_info", nil)
				if info["version"] != newV {
					return errf("abrió la %v", info["version"])
				}
				if hash(filepath.Join(app, "bakin.exe")) != hash(*newExe) {
					return errf("el exe no es el nuevo")
				}
				if b, _ := os.ReadFile(filepath.Join(app, "resources", "notes.txt")); string(b) != newV {
					return errf("no trajo sus archivos")
				}
				if _, err := os.Stat(filepath.Join(app, "unins000.exe")); err != nil {
					return errf("borró lo que el paquete no trae")
				}
				// the helper finishes once it sees the window: wait for its log line
				log := filepath.Join(c.home, "updates", "helper.log")
				var text string
				for i := 0; i < 50; i++ {
					b, _ := os.ReadFile(log)
					if text = string(b); strings.Contains(text, "listo") {
						break
					}
					time.Sleep(200 * time.Millisecond)
				}
				if !strings.Contains(text, "listo: la nueva abrió") || !strings.Contains(text, "música: true") {
					return errf("helper.log: %q", text)
				}
				if _, err := os.Stat(filepath.Join(app, ".bakin-update")); err == nil {
					return errf("quedó .bakin-update")
				}
				notes, _ := nw.post("/system", map[string]any{"method": "notices"})
				if !strings.Contains(fmt.Sprint(notes["result"]), "se actualizó") {
					return errf("no lo dijo: %v", notes)
				}
				st, _ = nw.sys("update_status", nil)
				if st["state"] == "ready" {
					return errf("sigue ofreciendo la misma: %v", st)
				}
				nw.post("/quit", map[string]any{})
				return nil
			},
		},
		{
			name: "C364 «Instalar al salir»: Salir de Bakin la deja actualizada sin abrirla de nuevo",
			pkg:  good, signOver: good,
			run: func(c copyRun, app string, s *server) error {
				if _, err := c.sys("update_settings", map[string]any{"at_quit": true}); err != nil {
					return err
				}
				if st, _ := c.sys("update_check_wait", nil); st["state"] != "ready" {
					return errf("no quedó lista: %v", st)
				}
				c.sys("tray_click", map[string]any{"item": "quit"})
				log := filepath.Join(c.home, "updates", "helper.log")
				var text string
				for i := 0; i < 300; i++ {
					b, _ := os.ReadFile(log)
					if text = string(b); strings.Contains(text, "listo") || strings.Contains(text, "volver") {
						break
					}
					time.Sleep(200 * time.Millisecond)
				}
				if !strings.Contains(text, "listo (al salir)") {
					return errf("helper.log: %q", text)
				}
				if hash(filepath.Join(app, "bakin.exe")) != hash(*newExe) {
					return errf("el exe no es el nuevo")
				}
				time.Sleep(time.Second)
				if c2, err := readProbe(c.home); err == nil && c2.pid != c.pid {
					return errf("abrió Bakin de nuevo")
				}
				return nil
			},
		},
		{
			name: "C365 solo con el instalador de la 0.x: lo dice y no instala nada",
			pkg:  good, signOver: good, noZip: true,
			run: func(c copyRun, app string, s *server) error {
				st, err := c.sys("update_check_wait", nil)
				if err != nil {
					return err
				}
				if st["state"] != "installer_only" || !strings.Contains(fmt.Sprint(st["message"]), "instalador") {
					return errf("estado: %v", st)
				}
				if _, err := c.sys("update_install", nil); err == nil {
					return errf("instaló")
				}
				return nil
			},
		},
	}

	for i, sc := range scenarios {		if *only != "" && !strings.Contains(sc.name, *only) {
			continue
		}
		dir := filepath.Join(work, fmt.Sprintf("s%d", i))
		app, home, srv := filepath.Join(dir, "Bakin"), filepath.Join(dir, "home"), filepath.Join(dir, "srv")
		os.MkdirAll(home, 0o755)
		os.MkdirAll(srv, 0o755)
		if err := copyFile(*oldExe, filepath.Join(app, "bakin.exe")); err != nil {
			return err
		}
		os.WriteFile(filepath.Join(app, "unins000.exe"), []byte("uninstaller"), 0o644)
		name := "bakin-" + newV + ".zip"
		os.WriteFile(filepath.Join(srv, name), sc.pkg, 0o644)
		s, err := startServer(srv)
		if err != nil {
			return err
		}
		zipURL := s.url(name)
		if sc.noZip {
			zipURL = ""
		}
		os.WriteFile(filepath.Join(srv, "latest.json"), feed(newV, zipURL, k.sign(sc.signOver, name, newV, true), s.url("setup.exe"), k.sign([]byte("x"), "setup.exe", newV, true)), 0o644)
		cmd := exec.Command(filepath.Join(app, "bakin.exe"), "--at", "20", "40", "--size", "1100", "720")
		cmd.Env = append(os.Environ(), "BAKIN_HOME="+home, "BAKIN_SAMPLE=1", "BAKIN_PROBE=1", "BAKIN_MUTE=1", "BAKIN_NO_ANIM=1",
			"BAKIN_UPDATE_URL="+s.url("latest.json"), "BAKIN_UPDATE_PUBKEY="+k.pubB64())
		cmd.Env = append(cmd.Env, sc.env...)
		out, _ := os.Create(filepath.Join(dir, "out.txt"))
		cmd.Stdout, cmd.Stderr = out, out
		if err := cmd.Start(); err != nil {
			return err
		}
		c, err := waitProbe(home, 0, 60*time.Second)
		if err == nil {
			err = sc.run(c, app, s)
		}
		// only the fixture server was asked, and only for the feed and the package
		for _, p := range s.requests() {
			if p != "/latest.json" && p != "/"+name {
				err = errf("%v; pidió %s", err, p)
			}
		}
		check(sc.name, err)
		stopAll(dir)
		out.Close()
		time.Sleep(500 * time.Millisecond)
	}
	if failures > 0 {
		return errf("%d falla(s)", failures)
	}
	fmt.Println("update test: todo bien")
	return nil
}
