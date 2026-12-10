package main

import (
	"strconv"
	"strings"
)

// A state: what to do on each side, from a freshly opened window, before the capture.
//
// Steps, one per string: `[n:|w:]op args` (n: native only, w: web only; `?` after the op =
// optional, the run goes on if it fails):
//
//	click <id>          native: the probe's /invoke (a click inside the window); web: element.click()
//	right|double|hover <id>   the pointer inside the window (native: messages to its own HWND;
//	                    web: CDP's in-page mouse events)
//	wheel <id> <delta>  a wheel turn over it
//	key <keys>          "ctrl-k", "escape", "shift-tab", "down down enter"
//	tab <n>             Tab n times
//	focus <id>          native: Tab until it has the focus; web: focus({focusVisible: true})
//	type <id|-> <text>  into that field (or the focused one)
//	act <action> [json] native action (GPUI), sys <method> [json] the system layer, engine <m> [json]
//	js <code>           web only, awaited
//	wait <ms>, waitfor <id>
//
// A web target can be a CSS selector: `css:#settings-nav [data-sec=general]`.
type state struct {
	Area, Name string
	Steps      []string
	// the web mini page's own steps (Mini states)
	MiniSteps []string
	Mini      bool
	// OwnLib: it downloads, so it gets its own copy of the library (never the shared one)
	OwnLib     bool
	FirstRun   bool
	NativeOnly bool
	WebOnly    bool
	Settle     int // extra ms before the capture (thumbnails, covers)
	// Instant: a frame of something moving (the mini's menu while it opens): no pause between
	// steps or before the capture, so the last `wait` is the time since the trigger
	Instant bool
	Env     map[string]string
	Note    string
}

type step struct {
	side, op, arg, text, raw string
	n                        int
	optional                 bool
}

func parseStep(raw string) step {
	s := step{raw: raw}
	r := raw
	if strings.HasPrefix(r, "n:") || strings.HasPrefix(r, "w:") {
		s.side, r = r[:1], r[2:]
	}
	op, rest, _ := strings.Cut(r, " ")
	if strings.HasSuffix(op, "?") {
		s.optional, op = true, strings.TrimSuffix(op, "?")
	}
	s.op = op
	switch op {
	case "wait", "tab":
		s.n, _ = strconv.Atoi(rest)
	case "wheel":
		id, d, _ := strings.Cut(rest, " ")
		s.arg = id
		s.n, _ = strconv.Atoi(d)
	case "type", "act", "sys", "engine":
		a, t, _ := strings.Cut(rest, " ")
		if a == "-" {
			a = ""
		}
		s.arg, s.text = a, t
	default:
		s.arg = rest
	}
	return s
}

func (st *state) steps() []step {
	out := make([]step, 0, len(st.Steps))
	for _, r := range st.Steps {
		out = append(out, parseStep(r))
	}
	return out
}

func (st *state) miniSteps() []step {
	out := make([]step, 0, len(st.MiniSteps))
	for _, r := range st.MiniSteps {
		out = append(out, parseStep(r))
	}
	return out
}

func findState(area, name string) *state {
	for _, s := range statesFor(area) {
		if s.Name == name {
			return s
		}
	}
	return nil
}

func statesFor(area string) []*state {
	var list []*state
	switch area {
	case "a":
		list = areaMusic()
	case "b":
		list = areaDownloads()
	case "c":
		list = areaImages()
	case "d":
		list = areaSettings()
	}
	for _, s := range list {
		s.Area = area
	}
	return list
}

// A width token: "1280", or "1280s150" for 1280 logical px at 150 % (-scaled).
func splitWidth(w string) (width, scale int) {
	base, s, ok := strings.Cut(w, "s")
	width, _ = strconv.Atoi(base)
	scale = 100
	if ok {
		if v, err := strconv.Atoi(s); err == nil && v > 0 {
			scale = v
		}
	}
	return width, scale
}

// both: the same steps on both sides.
func both(steps ...string) []string { return steps }
