package main

import (
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"os"
	"os/exec"
	"strings"
	"sync"
	"time"

	"github.com/gorilla/websocket"
)

// The web/Tauri test copy (the CDP smoke's build: `bakin-desktop.exe` with its own identifier and
// a remote-debugging port), driven over the Chrome DevTools Protocol. The viewport is set with
// Emulation.setDeviceMetricsOverride (the window itself never moves), input is CDP's in-page
// input and the capture is Page.captureScreenshot: nothing reaches the user's desktop.
type webApp struct {
	port int
	cmd  *exec.Cmd
	done chan struct{}
}

type cdp struct {
	ws      *websocket.Conn
	mu      sync.Mutex
	id      int
	pending map[int]chan cdpMsg
	pmu     sync.Mutex
	closed  chan struct{}
}

type cdpMsg struct {
	ID     int             `json:"id"`
	Method string          `json:"method"`
	Result json.RawMessage `json:"result"`
	Error  *struct {
		Message string `json:"message"`
	} `json:"error"`
}

func launchWeb(exe string, env []string, port int, logPath string) (*webApp, error) {
	out, err := os.OpenFile(logPath, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o644)
	if err != nil {
		return nil, err
	}
	cmd := exec.Command(exe)
	cmd.Env = env
	cmd.Stdout, cmd.Stderr = out, out
	if err := cmd.Start(); err != nil {
		out.Close()
		return nil, err
	}
	w := &webApp{port: port, cmd: cmd, done: make(chan struct{})}
	go func() { _ = cmd.Wait(); out.Close(); close(w.done) }()
	return w, nil
}

type target struct {
	Type string `json:"type"`
	URL  string `json:"url"`
	WS   string `json:"webSocketDebuggerUrl"`
}

func (w *webApp) targets() ([]target, error) {
	c := &http.Client{Timeout: 3 * time.Second}
	r, err := c.Get(fmt.Sprintf("http://127.0.0.1:%d/json", w.port))
	if err != nil {
		return nil, err
	}
	defer r.Body.Close()
	var t []target
	return t, json.NewDecoder(r.Body).Decode(&t)
}

// page connects to the page whose URL has `part` (and not `not`), waiting up to `wait`.
func (w *webApp) page(part, not string, wait time.Duration) (*cdp, error) {
	deadline := time.Now().Add(wait)
	for {
		select {
		case <-w.done:
			return nil, errors.New("la copia web se cerró")
		default:
		}
		ts, _ := w.targets()
		for _, t := range ts {
			if t.Type == "page" && strings.Contains(t.URL, part) && (not == "" || !strings.Contains(t.URL, not)) {
				return dialCDP(t.WS)
			}
		}
		if time.Now().After(deadline) {
			return nil, fmt.Errorf("no apareció la página %s", part)
		}
		time.Sleep(300 * time.Millisecond)
	}
}

func (w *webApp) kill() {
	if w.cmd.Process != nil {
		_ = w.cmd.Process.Kill()
	}
	select {
	case <-w.done:
	case <-time.After(5 * time.Second):
	}
}

func dialCDP(url string) (*cdp, error) {
	d := websocket.Dialer{HandshakeTimeout: 10 * time.Second}
	ws, _, err := d.Dial(url, nil)
	if err != nil {
		return nil, err
	}
	ws.SetReadLimit(256 << 20)
	c := &cdp{ws: ws, pending: map[int]chan cdpMsg{}, closed: make(chan struct{})}
	go func() {
		defer close(c.closed)
		for {
			var m cdpMsg
			if err := ws.ReadJSON(&m); err != nil {
				return
			}
			if m.ID == 0 {
				continue
			}
			c.pmu.Lock()
			ch := c.pending[m.ID]
			delete(c.pending, m.ID)
			c.pmu.Unlock()
			if ch != nil {
				ch <- m
			}
		}
	}()
	return c, nil
}

func (c *cdp) close() { _ = c.ws.Close() }

func (c *cdp) send(method string, params any) (json.RawMessage, error) {
	c.mu.Lock()
	c.id++
	id := c.id
	ch := make(chan cdpMsg, 1)
	c.pmu.Lock()
	c.pending[id] = ch
	c.pmu.Unlock()
	if params == nil {
		params = map[string]any{}
	}
	err := c.ws.WriteJSON(map[string]any{"id": id, "method": method, "params": params})
	c.mu.Unlock()
	if err != nil {
		return nil, err
	}
	select {
	case m := <-ch:
		if m.Error != nil {
			return nil, fmt.Errorf("%s: %s", method, m.Error.Message)
		}
		return m.Result, nil
	case <-c.closed:
		return nil, fmt.Errorf("%s: la conexión se cerró", method)
	case <-time.After(30 * time.Second):
		return nil, fmt.Errorf("la página no respondió en 30 s (%s)", method)
	}
}

// eval runs an expression (awaiting promises) and returns its value as JSON.
func (c *cdp) eval(expr string) (json.RawMessage, error) {
	r, err := c.send("Runtime.evaluate", map[string]any{"expression": expr, "returnByValue": true, "awaitPromise": true})
	if err != nil {
		return nil, err
	}
	var v struct {
		Result struct {
			Value json.RawMessage `json:"value"`
		} `json:"result"`
		ExceptionDetails *struct {
			Text      string `json:"text"`
			Exception *struct {
				Description string `json:"description"`
			} `json:"exception"`
		} `json:"exceptionDetails"`
	}
	if err := json.Unmarshal(r, &v); err != nil {
		return nil, err
	}
	if v.ExceptionDetails != nil {
		if v.ExceptionDetails.Exception != nil {
			return nil, errors.New(firstLine(v.ExceptionDetails.Exception.Description))
		}
		return nil, errors.New(v.ExceptionDetails.Text)
	}
	return v.Result.Value, nil
}

func firstLine(s string) string {
	if i := strings.IndexByte(s, '\n'); i >= 0 {
		return s[:i]
	}
	return s
}

// viewport: w×h CSS px at `scale` (1 = 100 %, 1.5 = 150 %: the picture is then w·1.5 px wide)
func (c *cdp) viewport(w, h int, scale float64) error {
	_, err := c.send("Emulation.setDeviceMetricsOverride", map[string]any{"width": w, "height": h, "deviceScaleFactor": scale, "mobile": false})
	return err
}

func (c *cdp) screenshot(dest string) error {
	r, err := c.send("Page.captureScreenshot", map[string]any{"format": "png", "fromSurface": true})
	if err != nil {
		return err
	}
	var v struct {
		Data string `json:"data"`
	}
	if err := json.Unmarshal(r, &v); err != nil {
		return err
	}
	b, err := base64.StdEncoding.DecodeString(v.Data)
	if err != nil {
		return err
	}
	return os.WriteFile(dest, b, 0o644)
}

// ready waits for app.js to have wired the page (body.ready) in the given language.
func (c *cdp) ready(lang string, wait time.Duration) error {
	deadline := time.Now().Add(wait)
	for time.Now().Before(deadline) {
		r, err := c.eval(`({ lang: document.documentElement.lang, ready: document.body?.classList.contains('ready') || false })`)
		if err == nil {
			var v struct {
				Lang  string `json:"lang"`
				Ready bool   `json:"ready"`
			}
			_ = json.Unmarshal(r, &v)
			if v.Ready && (lang == "" || v.Lang == lang) {
				return nil
			}
		}
		time.Sleep(150 * time.Millisecond)
	}
	return fmt.Errorf("la página no quedó lista (%s)", lang)
}

var keyMap = map[string][3]any{ // name → key, code, windowsVirtualKeyCode
	"escape": {"Escape", "Escape", 27}, "tab": {"Tab", "Tab", 9}, "enter": {"Enter", "Enter", 13},
	"space": {" ", "Space", 32}, "up": {"ArrowUp", "ArrowUp", 38}, "down": {"ArrowDown", "ArrowDown", 40},
	"left": {"ArrowLeft", "ArrowLeft", 37}, "right": {"ArrowRight", "ArrowRight", 39}, "delete": {"Delete", "Delete", 46},
	"backspace": {"Backspace", "Backspace", 8}, "home": {"Home", "Home", 36}, "end": {"End", "End", 35},
	"f10": {"F10", "F10", 121}, "pageup": {"PageUp", "PageUp", 33}, "pagedown": {"PageDown", "PageDown", 34},
}

// key sends one or more space-separated combinations ("ctrl-k", "shift-tab", "escape", "n").
func (c *cdp) key(combos string) error {
	for _, combo := range strings.Fields(combos) {
		parts := strings.Split(combo, "-")
		name := parts[len(parts)-1]
		mods := 0
		for _, m := range parts[:len(parts)-1] {
			switch m {
			case "alt":
				mods |= 1
			case "ctrl":
				mods |= 2
			case "shift":
				mods |= 8
			}
		}
		var key, code string
		var vk int
		if k, ok := keyMap[name]; ok {
			key, code, vk = k[0].(string), k[1].(string), k[2].(int)
		} else if len(name) == 1 {
			ch := name
			key = ch
			up := strings.ToUpper(ch)
			if up[0] >= 'A' && up[0] <= 'Z' {
				code = "Key" + up
			} else if up[0] >= '0' && up[0] <= '9' {
				code = "Digit" + up
			}
			vk = int(up[0])
			if mods&8 != 0 {
				key = up
			}
		} else {
			return fmt.Errorf("tecla desconocida %s", combo)
		}
		down := map[string]any{"type": "keyDown", "key": key, "code": code, "windowsVirtualKeyCode": vk, "modifiers": mods}
		if len(key) == 1 && mods&2 == 0 && mods&1 == 0 {
			down["text"] = key
		}
		if _, err := c.send("Input.dispatchKeyEvent", down); err != nil {
			return err
		}
		if _, err := c.send("Input.dispatchKeyEvent", map[string]any{"type": "keyUp", "key": key, "code": code, "windowsVirtualKeyCode": vk, "modifiers": mods}); err != nil {
			return err
		}
	}
	return nil
}

func (c *cdp) center(id string) (float64, float64, error) {
	r, err := c.eval(fmt.Sprintf(`(() => { const e = %s; if (!e) return null; const b = e.getBoundingClientRect(); return { x: b.x + b.width / 2, y: b.y + b.height / 2, w: b.width, h: b.height }; })()`, webFind(id)))
	if err != nil {
		return 0, 0, err
	}
	var v *struct{ X, Y, W, H float64 }
	if err := json.Unmarshal(r, &v); err != nil || v == nil {
		return 0, 0, fmt.Errorf("no hay un elemento %s", id)
	}
	if v.W == 0 && v.H == 0 {
		return 0, 0, fmt.Errorf("%s no se ve", id)
	}
	return v.X, v.Y, nil
}

func (c *cdp) mouse(kind string, x, y float64, button string, clicks int) error {
	_, err := c.send("Input.dispatchMouseEvent", map[string]any{"type": kind, "x": x, "y": y, "button": button, "clickCount": clicks})
	return err
}

// webFind: a step's target as JS: an id, or a CSS selector when it starts with «css:».
func webFind(target string) string {
	if strings.HasPrefix(target, "css:") {
		b, _ := json.Marshal(strings.TrimPrefix(target, "css:"))
		return fmt.Sprintf("document.querySelector(%s)", b)
	}
	b, _ := json.Marshal(target)
	return fmt.Sprintf("document.getElementById(%s)", b)
}

func (c *cdp) run(st step) error {
	switch st.op {
	case "click":
		_, err := c.eval(fmt.Sprintf(`(() => { const e = %s; if (!e) throw new Error('no hay %s'); e.click(); })()`, webFind(st.arg), jsq(st.arg)))
		time.Sleep(250 * time.Millisecond)
		return err
	case "hover", "move":
		x, y, err := c.center(st.arg)
		if err != nil {
			return err
		}
		return c.mouse("mouseMoved", x, y, "none", 0)
	case "right", "double":
		x, y, err := c.center(st.arg)
		if err != nil {
			return err
		}
		btn, n := "right", 1
		if st.op == "double" {
			btn, n = "left", 2
		}
		_ = c.mouse("mouseMoved", x, y, "none", 0)
		if err := c.mouse("mousePressed", x, y, btn, n); err != nil {
			return err
		}
		err = c.mouse("mouseReleased", x, y, btn, n)
		time.Sleep(250 * time.Millisecond)
		return err
	case "wheel":
		x, y, err := c.center(st.arg)
		if err != nil {
			return err
		}
		_, err = c.send("Input.dispatchMouseEvent", map[string]any{"type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": -st.n})
		time.Sleep(300 * time.Millisecond)
		return err
	case "key":
		err := c.key(st.arg)
		time.Sleep(150 * time.Millisecond)
		return err
	case "tab":
		for i := 0; i < st.n; i++ {
			if err := c.key("tab"); err != nil {
				return err
			}
		}
		return nil
	case "focus":
		_, err := c.eval(fmt.Sprintf(`(() => { const e = %s; if (!e) throw new Error('no hay %s'); e.focus({ focusVisible: true }); })()`, webFind(st.arg), jsq(st.arg)))
		return err
	case "type":
		if st.arg != "" {
			if _, err := c.eval(fmt.Sprintf(`(() => { const e = %s; if (!e) throw new Error('no hay %s'); (e.matches('input,textarea') ? e : (e.querySelector('input,textarea') || e.shadowRoot?.querySelector('input,textarea') || e)).focus(); })()`, webFind(st.arg), jsq(st.arg))); err != nil {
				return err
			}
		}
		_, err := c.send("Input.insertText", map[string]any{"text": st.text})
		time.Sleep(200 * time.Millisecond)
		return err
	case "js":
		_, err := c.eval(st.arg)
		return err
	case "engine":
		params := st.text
		if params == "" {
			params = "{}"
		}
		_, err := c.eval(fmt.Sprintf(`window.__TAURI__.core.invoke('engine_call', { method: %q, params: %s })`, st.arg, params))
		return err
	case "wait":
		time.Sleep(time.Duration(st.n) * time.Millisecond)
		return nil
	case "waitfor":
		for i := 0; i < 100; i++ {
			r, err := c.eval(fmt.Sprintf(`(() => { const e = %s; if (!e) return false; const b = e.getBoundingClientRect(); return b.width > 0 && b.height > 0; })()`, webFind(st.arg)))
			if err == nil && string(r) == "true" {
				return nil
			}
			time.Sleep(100 * time.Millisecond)
		}
		return fmt.Errorf("%s no apareció", st.arg)
	case "act", "sys":
		return nil // native only
	}
	return fmt.Errorf("paso desconocido %s", st.op)
}

func jsq(s string) string { return strings.NewReplacer(`'`, `\'`, `\`, `\\`).Replace(s) }
