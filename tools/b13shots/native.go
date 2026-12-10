package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"
)

// A native test copy (`bakin --features probe`), driven over its probe (127.0.0.1, a token from
// <BAKIN_HOME>/probe.json, a port of its own). Its window opens without focus at the bottom of
// the z-order; input goes into the window only (in-window dispatch or messages to its own HWND);
// the capture is the probe's PrintWindow. Never the user's mouse, keyboard or desktop.
type nativeApp struct {
	exe   string
	home  string
	port  int
	token string
	cmd   *exec.Cmd
	out   *os.File
	http  *http.Client
}

type probeFile struct {
	Port  int    `json:"port"`
	Token string `json:"token"`
}

func launchNative(exe, home string, env []string, args []string, logPath string) (*nativeApp, error) {
	_ = os.Remove(filepath.Join(home, "probe.json"))
	out, err := os.OpenFile(logPath, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o644)
	if err != nil {
		return nil, err
	}
	cmd := exec.Command(exe, args...)
	cmd.Env = env
	cmd.Stdout, cmd.Stderr = out, out
	if err := cmd.Start(); err != nil {
		out.Close()
		return nil, err
	}
	a := &nativeApp{exe: exe, home: home, cmd: cmd, out: out, http: &http.Client{Timeout: 30 * time.Second}}
	exited := make(chan error, 1)
	go func() { exited <- cmd.Wait() }()
	deadline := time.Now().Add(30 * time.Second)
	for {
		b, err := os.ReadFile(filepath.Join(home, "probe.json"))
		if err == nil {
			var p probeFile
			if json.Unmarshal(b, &p) == nil && p.Port > 0 {
				a.port, a.token = p.Port, p.Token
				break
			}
		}
		select {
		case e := <-exited:
			out.Close()
			return nil, fmt.Errorf("bakin se cerró al abrir: %v", e)
		default:
		}
		if time.Now().After(deadline) {
			a.kill()
			return nil, errors.New("la sonda no apareció en 30 s")
		}
		time.Sleep(100 * time.Millisecond)
	}
	go func() { <-exited; out.Close() }()
	// answers once the window has drawn
	if _, err := a.call("GET", "/state", nil); err != nil {
		a.kill()
		return nil, err
	}
	return a, nil
}

func (a *nativeApp) call(method, path string, body any) ([]byte, error) {
	var rd io.Reader
	if body != nil {
		b, _ := json.Marshal(body)
		rd = bytes.NewReader(b)
	}
	req, _ := http.NewRequest(method, fmt.Sprintf("http://127.0.0.1:%d%s", a.port, path), rd)
	req.Header.Set("Authorization", "Bearer "+a.token)
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	r, err := a.http.Do(req)
	if err != nil {
		return nil, err
	}
	defer r.Body.Close()
	b, _ := io.ReadAll(r.Body)
	if r.StatusCode != 200 {
		return b, fmt.Errorf("%s %s: %d %s", method, path, r.StatusCode, strings.TrimSpace(string(b)))
	}
	return b, nil
}

type node struct {
	ID          string                       `json:"id"`
	Role        string                       `json:"role"`
	Label       string                       `json:"label"`
	Text        string                       `json:"text"`
	Visible     bool                         `json:"visible"`
	Enabled     bool                         `json:"enabled"`
	Focused     bool                         `json:"focused"`
	Interactive bool                         `json:"interactive"`
	Bounds      struct{ X, Y, W, H float64 } `json:"bounds"`
}

type tree struct {
	Nodes []node `json:"nodes"`
}

func (a *nativeApp) tree() (*tree, error) {
	b, err := a.call("GET", "/tree", nil)
	if err != nil {
		return nil, err
	}
	var t tree
	return &t, json.Unmarshal(b, &t)
}

func (a *nativeApp) has(id string) bool {
	t, err := a.tree()
	if err != nil {
		return false
	}
	for _, n := range t.Nodes {
		if n.ID == id && n.Visible {
			return true
		}
	}
	return false
}

func (a *nativeApp) keys(k string) (string, error) {
	b, err := a.call("POST", "/keys", map[string]any{"keys": k})
	if err != nil {
		return "", err
	}
	var r struct {
		Focused string `json:"focused"`
	}
	_ = json.Unmarshal(b, &r)
	return r.Focused, nil
}

func (a *nativeApp) screenshot(dest string) error {
	req, _ := http.NewRequest("GET", fmt.Sprintf("http://127.0.0.1:%d/screenshot", a.port), nil)
	req.Header.Set("Authorization", "Bearer "+a.token)
	r, err := a.http.Do(req)
	if err != nil {
		return err
	}
	defer r.Body.Close()
	b, _ := io.ReadAll(r.Body)
	if r.StatusCode != 200 {
		return fmt.Errorf("/screenshot: %d %s", r.StatusCode, strings.TrimSpace(string(b)))
	}
	return os.WriteFile(dest, b, 0o644)
}

func (a *nativeApp) quit() {
	_, _ = a.call("POST", "/quit", map[string]any{})
	done := make(chan struct{})
	go func() {
		for i := 0; i < 50; i++ {
			if a.cmd.ProcessState != nil {
				break
			}
			time.Sleep(100 * time.Millisecond)
		}
		close(done)
	}()
	<-done
	a.kill()
}

func (a *nativeApp) kill() {
	if a.cmd != nil && a.cmd.Process != nil && a.cmd.ProcessState == nil {
		_ = a.cmd.Process.Kill()
	}
}

// resolve: `^prefix` (or `^prefix#k`) is the first (k-th) visible node whose id starts with prefix.
func (a *nativeApp) resolve(id string) (string, error) {
	if !strings.HasPrefix(id, "^") {
		return id, nil
	}
	prefix, nth := id[1:], 1
	if i := strings.LastIndex(prefix, "#"); i >= 0 {
		fmt.Sscanf(prefix[i+1:], "%d", &nth)
		prefix = prefix[:i]
	}
	t, err := a.tree()
	if err != nil {
		return "", err
	}
	k := 0
	for _, n := range t.Nodes {
		if n.Visible && n.Interactive && strings.HasPrefix(n.ID, prefix) {
			k++
			if k == nth {
				return n.ID, nil
			}
		}
	}
	return "", fmt.Errorf("no hay un nodo %s número %d", prefix, nth)
}

// run carries out one step on the native copy.
func (a *nativeApp) run(st step) error {
	if strings.HasPrefix(st.arg, "^") {
		id, err := a.resolve(st.arg)
		if err != nil {
			return err
		}
		st.arg = id
	}
	switch st.op {
	case "via":
		// `via <click|right> <id> <a,b,c>`: the step on <id> when it is in the window, else the
		// clicks a, b, c in order: the way a narrow window gets there (at ≤ 900 px the brand's
		// version is gone and Configuración › General has the version and «Novedades», C691)
		f := strings.Fields(st.arg)
		if len(f) != 3 {
			return fmt.Errorf("via: hace falta «via <op> <id> <a,b,c>»: %q", st.arg)
		}
		if a.has(f[1]) {
			return a.run(step{op: f[0], arg: f[1], raw: st.raw})
		}
		for _, id := range strings.Split(f[2], ",") {
			if _, err := a.call("POST", "/invoke", map[string]any{"id": id}); err != nil {
				return err
			}
			time.Sleep(300 * time.Millisecond)
		}
		return nil
	case "click":
		_, err := a.call("POST", "/invoke", map[string]any{"id": st.arg})
		if err != nil && strings.Contains(err.Error(), "no hay un nodo") && a.has("btn-side") {
			// a narrow window keeps the sidebar in a drawer: open it, then try again
			if _, e := a.call("POST", "/invoke", map[string]any{"id": "btn-side"}); e == nil {
				time.Sleep(300 * time.Millisecond)
				_, err = a.call("POST", "/invoke", map[string]any{"id": st.arg})
			}
		}
		return err
	case "right", "double", "move", "wheel":
		kind := st.op
		if kind == "hover" {
			kind = "move"
		}
		body := map[string]any{"id": st.arg, "kind": kind}
		if st.op == "wheel" {
			body["delta"] = st.n
		}
		_, err := a.call("POST", "/mouse", body)
		return err
	case "hover":
		_, err := a.call("POST", "/mouse", map[string]any{"id": st.arg, "kind": "move"})
		return err
	case "key":
		_, err := a.keys(st.arg)
		return err
	case "tab":
		for i := 0; i < st.n; i++ {
			if _, err := a.keys("tab"); err != nil {
				return err
			}
		}
		return nil
	case "focus":
		for i := 0; i < 120; i++ {
			f, err := a.keys("tab")
			if err != nil {
				return err
			}
			if f == st.arg {
				return nil
			}
		}
		return fmt.Errorf("Tab nunca llegó a %s", st.arg)
	case "type":
		var ks []string
		for _, r := range st.text {
			switch r {
			case ' ':
				ks = append(ks, "space")
			default:
				ks = append(ks, string(r))
			}
		}
		if st.arg != "" {
			if _, err := a.call("POST", "/invoke", map[string]any{"id": st.arg}); err != nil {
				return err
			}
		}
		_, err := a.keys(strings.Join(ks, " "))
		return err
	case "act":
		var data any
		if st.text != "" {
			_ = json.Unmarshal([]byte(st.text), &data)
		}
		_, err := a.call("POST", "/action", map[string]any{"name": st.arg, "data": data})
		return err
	case "sys":
		var params any = map[string]any{}
		if st.text != "" {
			_ = json.Unmarshal([]byte(st.text), &params)
		}
		_, err := a.call("POST", "/system", map[string]any{"method": st.arg, "params": params})
		return err
	case "engine":
		var params any = map[string]any{}
		if st.text != "" {
			_ = json.Unmarshal([]byte(st.text), &params)
		}
		_, err := a.call("POST", "/engine", map[string]any{"method": st.arg, "params": params})
		return err
	case "wait":
		time.Sleep(time.Duration(st.n) * time.Millisecond)
		return nil
	case "waitfor":
		for i := 0; i < 100; i++ {
			if a.has(st.arg) {
				return nil
			}
			time.Sleep(100 * time.Millisecond)
		}
		return fmt.Errorf("%s no apareció", st.arg)
	case "js":
		return nil // web only
	}
	return fmt.Errorf("paso desconocido %s", st.op)
}
