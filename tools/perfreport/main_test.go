package main

import (
	"bytes"
	"fmt"
	"math"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// gen writes a log shaped like Bakin's (bakin_core::perf) with every kind of record; `slow`
// multiplies the screens' and searches' times (a regression to find).
func gen(slow float64) string {
	var b strings.Builder
	t := 1_796_000_000_000.0
	line := func(up float64, k, n string, ms *float64, f map[string]float64) {
		fmt.Fprintf(&b, `{"t":%.0f,"up":%.2f,"k":"%s","n":"%s"`, t+up*1000, up, k, n)
		if ms != nil {
			fmt.Fprintf(&b, `,"ms":%.2f`, *ms)
		}
		for key, v := range f {
			fmt.Fprintf(&b, `,"%s":%g`, key, v)
		}
		b.WriteString("}\n")
	}
	p := func(x float64) *float64 { return &x }
	for s := 0; s < 2; s++ {
		line(0, "session", "on", nil, map[string]float64{"cpus": 16})
		line(0.1, "startup", "main", p(80), nil)
		line(0.4, "startup", "library_ready", p(420), map[string]float64{"items": 6000, "songs": 5200, "pictures": 800})
		line(0.6, "startup", "window_open", p(600), nil)
		line(0.7, "startup", "first_render", p(640), nil)
		for i := 0; i < 20; i++ {
			up := 1 + float64(i)
			line(up, "screen", "music.songs", p(slow*(10+float64(i))), nil)
			line(up, "ready", "music.songs", p(slow*(12+float64(i))), map[string]float64{"rows": 5200})
			line(up, "screen", "settings.downloads", p(slow*30), nil)
			line(up, "ready", "settings.downloads", p(slow*400), map[string]float64{"rows": 0})
			line(up, "search", "search.music", p(slow*(280+float64(i))), map[string]float64{"len": 4, "rows": 12, "debounce_ms": 250})
			line(up, "list", "music.load", p(9), map[string]float64{"rows": 5200})
		}
		for i := 0; i < 6; i++ {
			up := 10 * float64(i+1)
			line(up, "frames", "main", nil, map[string]float64{"frames": 600, "p50": 2, "p95": 6, "p99": 14, "max": 40, "avg": 2.5, "dropped": 3, "scrolling": 1, "scroll_frames": 200, "scroll_p95": 8})
			line(up, "frames", "mini", nil, map[string]float64{"frames": 10, "p50": 1, "p95": 2, "p99": 2, "max": 3, "avg": 1, "dropped": 0, "scrolling": 0})
			line(up, "agg", "thumb.make", p(20), map[string]float64{"count": 50, "p50": 20, "p95": 45, "p99": 60, "max": 80, "avg": 22})
			line(up, "count", "player.underrun", nil, map[string]float64{"count": 1, "period_s": 10})
			// once a minute, like MEMORY_EVERY
			line(60*float64(i+1), "memory", "process", nil, map[string]float64{"private_mb": 150 + float64(i)*5, "ws_mb": 180, "peak_ws_mb": 200, "tm_mb": 90 + float64(i)})
		}
		line(70, "player", "start", p(85), nil)
		line(71, "work", "library.scan", p(1500), map[string]float64{"items": 6000})
		line(72, "work", "download.media", p(42000), map[string]float64{"prepare_ms": 3000, "download_ms": 35000, "post_ms": 4000, "files": 1, "ok": 1})
		line(73, "request", "catalog.search", p(900), map[string]float64{"ok": 1})
		line(74, "work", "catalog.spawn", p(1200), nil)
		line(75, "slow", "music.list_load", p(140), nil)
		line(76, "memory", "peak", nil, map[string]float64{"private_mb": 180, "ws_mb": 200})
		t += 3_600_000
	}
	b.WriteString("not json\n{\"broken\":\n")
	return b.String()
}

func TestReportOfAGeneratedLog(t *testing.T) {
	recs := Parse(strings.NewReader(gen(1)))
	if len(recs) < 100 {
		t.Fatalf("only %d records", len(recs))
	}
	var out bytes.Buffer
	Report(&out, recs)
	text := out.String()
	for _, want := range []string{
		"2 sesiones",
		"library_ready", "6000 elementos", "5200 temas",
		"settings.downloads", "music.songs",
		"search.music", "leer music.load",
		"main", "mini", "perdidos",
		"start", "cortes (underruns)",
		"library.scan", "download.media", "prepare 3.00 s", "catalog.search", "catalog.spawn", "thumb.make",
		"tendencia", "pico 180.0 MB",
		"music.list_load",
	} {
		if !strings.Contains(text, want) {
			t.Errorf("%q missing in:\n%s", want, text)
		}
	}
	// the slowest screen first: settings.downloads (ready 400 ms) has the higher paint p95 (30 vs 29)
	if strings.Index(text, "settings.downloads") > strings.Index(text, "music.songs\t") && strings.Index(text, "music.songs\t") >= 0 {
		t.Errorf("slowest screen not first:\n%s", text)
	}
	// memory rises 5 MB a minute within each session = 300 MB/h (not the drop between sessions)
	m := memory(recs)
	if m.Samples != 12 || m.PeakPrivate != 180 || math.Abs(m.SlopePerHour-300) > 1 || math.Abs(m.SpanHours*60-10) > 0.01 {
		t.Errorf("memory %+v", m)
	}
	if m.TMSamples != 12 || m.TMPeak != 95 || !strings.Contains(text, "Administrador de tareas  primera 90.0 MB") {
		t.Errorf("the Task Manager's number %+v:\n%s", m, text)
	}
	if !strings.Contains(text, "tendencia +300.0 MB/h") {
		t.Errorf("trend line:\n%s", text)
	}
}

// QA C1034: the user's log (2026-12-09) said «tendencia +64297.7 MB/h» for 19 samples a minute
// apart whose private memory went 161.9 → 154.5 MB (peak 282). A second session with two samples
// a second apart (the sample taken when quitting) weighed as much as the whole other session.
func TestMemoryTrendIsNotThrownByAShortSession(t *testing.T) {
	var b strings.Builder
	t0 := 1_796_000_000_000.0
	rec := func(ms float64, k, n string, mb float64) {
		fmt.Fprintf(&b, `{"t":%.0f,"up":0,"k":"%s","n":"%s","private_mb":%g}`+"\n", t0+ms, k, n, mb)
	}
	rec(0, "session", "on", 0)
	// 17 samples a minute apart, a bump in the middle (282 MB), back down to 154.5
	for i := 0; i < 17; i++ {
		mb := 160.0 - float64(i)*0.35
		if i == 8 {
			mb = 282
		}
		rec(float64(i)*60_000, "memory", "process", mb)
	}
	// a short session: two samples a second apart, 36 MB apart (startup still loading)
	rec(3_600_000, "session", "on", 0)
	rec(3_600_000+500, "memory", "process", 120)
	rec(3_601_500, "memory", "process", 156)
	m := memory(Parse(strings.NewReader(b.String())))
	if m.Samples != 19 || math.IsNaN(m.SlopePerHour) || math.Abs(m.SlopePerHour) > 60 {
		t.Errorf("trend %+v (a few MB/h either way, never tens of thousands)", m)
	}
	// a log of a few minutes has no trend at all, whatever it holds
	b.Reset()
	rec(0, "session", "on", 0)
	rec(0, "memory", "process", 100)
	rec(1_000, "memory", "process", 200)
	rec(120_000, "memory", "process", 210)
	m = memory(Parse(strings.NewReader(b.String())))
	if !math.IsNaN(m.SlopePerHour) || !strings.HasPrefix(trend(m), "tendencia – (2 min") {
		t.Errorf("a 2 min log has a trend: %+v %q", m, trend(m))
	}
}

func TestRegressionsAgainstAnOlderLog(t *testing.T) {
	before := Parse(strings.NewReader(gen(1)))
	now := Parse(strings.NewReader(gen(2)))
	regs := Compare(before, now)
	names := map[string]bool{}
	for _, r := range regs {
		names[r.Name] = true
	}
	for _, want := range []string{"screen music.songs p95", "ready settings.downloads p95", "search search.music p95"} {
		if !names[want] {
			t.Errorf("%s not reported: %+v", want, regs)
		}
	}
	if names["work library.scan p95"] || names["arranque main (mediana)"] {
		t.Errorf("unchanged metrics reported: %+v", regs)
	}
	if len(Compare(before, before)) != 0 {
		t.Error("a log against itself has regressions")
	}
}

func TestRotatedCopiesAreReadOldestFirst(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "perf.jsonl")
	os.WriteFile(path+".2", []byte(`{"t":1,"up":0,"k":"startup","n":"main","ms":100}`+"\n"), 0o644)
	os.WriteFile(path+".1", []byte(`{"t":2,"up":0,"k":"startup","n":"main","ms":200}`+"\n"), 0o644)
	os.WriteFile(path, []byte(`{"t":3,"up":0,"k":"startup","n":"main","ms":300}`+"\n"), 0o644)
	recs, err := Load(path, true)
	if err != nil || len(recs) != 3 || recs[0].Ms != 100 || recs[2].Ms != 300 {
		t.Fatalf("%v %+v", err, recs)
	}
	recs, _ = Load(path, false)
	if len(recs) != 1 {
		t.Fatalf("-no-rotated read %d", len(recs))
	}
	if _, err := Load(filepath.Join(dir, "none.jsonl"), true); err == nil {
		t.Error("a missing file is an error")
	}
}

func TestPercentiles(t *testing.T) {
	xs := []float64{5, 1, 4, 2, 3}
	if Pct(xs, 50) != 3 || Pct(xs, 100) != 5 || Pct(xs, 1) != 1 || !math.IsNaN(Pct(nil, 50)) {
		t.Error("percentiles")
	}
	if s := slope([]float64{0, 1, 2}, []float64{10, 12, 14}); math.Abs(s-2) > 1e-9 {
		t.Errorf("slope %v", s)
	}
}
