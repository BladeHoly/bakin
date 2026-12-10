// perfreport reads Bakin's Development Performance Telemetry (logs/perf.jsonl, written only when
// the user turns it on in Configuración › General › Desarrollo) and prints a readable summary:
// startup, the slowest screens, searches, frames per window, the player, long work, memory and
// slow actions, and, given an older file, what got slower.
//
//	go run ./tools/perfreport                      # %LOCALAPPDATA%\BakinData\logs\perf.jsonl
//	go run ./tools/perfreport path\to\perf.jsonl
//	go run ./tools/perfreport -prev old.jsonl new.jsonl
//
// The rotated copies (perf.jsonl.3 … .1) are read before the file unless -no-rotated. Everything
// stays on this PC: the tool only reads files.
package main

import (
	"bufio"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"math"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"text/tabwriter"
)

// Rec is one line of perf.jsonl.
type Rec struct {
	T     float64
	Up    float64
	Kind  string
	Name  string
	Ms    float64
	HasMs bool
	F     map[string]float64
}

// Load reads a perf.jsonl (and its rotated copies, oldest first, when rotated is true).
func Load(path string, rotated bool) ([]Rec, error) {
	var files []string
	if rotated {
		for n := 9; n >= 1; n-- {
			p := fmt.Sprintf("%s.%d", path, n)
			if _, err := os.Stat(p); err == nil {
				files = append(files, p)
			}
		}
	}
	files = append(files, path)
	var out []Rec
	found := false
	for _, f := range files {
		fh, err := os.Open(f)
		if err != nil {
			continue
		}
		found = true
		recs := Parse(fh)
		fh.Close()
		out = append(out, recs...)
	}
	if !found {
		return nil, fmt.Errorf("no está %s", path)
	}
	sort.SliceStable(out, func(i, j int) bool { return out[i].T < out[j].T })
	return out, nil
}

// Parse reads records from JSON lines, skipping what isn't one.
func Parse(r io.Reader) []Rec {
	var out []Rec
	sc := bufio.NewScanner(r)
	sc.Buffer(make([]byte, 0, 64*1024), 1024*1024)
	for sc.Scan() {
		line := strings.TrimSpace(sc.Text())
		if line == "" {
			continue
		}
		var m map[string]any
		if json.Unmarshal([]byte(line), &m) != nil {
			continue
		}
		rec := Rec{F: map[string]float64{}}
		for k, v := range m {
			switch k {
			case "t":
				rec.T, _ = v.(float64)
			case "up":
				rec.Up, _ = v.(float64)
			case "k":
				rec.Kind, _ = v.(string)
			case "n":
				rec.Name, _ = v.(string)
			case "ms":
				if x, ok := v.(float64); ok {
					rec.Ms, rec.HasMs = x, true
				}
			default:
				if x, ok := v.(float64); ok {
					rec.F[k] = x
				}
			}
		}
		if rec.Kind == "" {
			continue
		}
		out = append(out, rec)
	}
	return out
}

// Pct is the p-th percentile (nearest rank) of xs; NaN when empty.
func Pct(xs []float64, p float64) float64 {
	if len(xs) == 0 {
		return math.NaN()
	}
	s := append([]float64(nil), xs...)
	sort.Float64s(s)
	rank := int(math.Ceil(p / 100 * float64(len(s))))
	if rank < 1 {
		rank = 1
	}
	if rank > len(s) {
		rank = len(s)
	}
	return s[rank-1]
}

func maxOf(xs []float64) float64 {
	m := math.NaN()
	for _, x := range xs {
		if math.IsNaN(m) || x > m {
			m = x
		}
	}
	return m
}

// Stat is a named set of durations.
type Stat struct {
	Name string
	Ms   []float64
	Sum  map[string]float64
}

func (s Stat) P(p float64) float64 { return Pct(s.Ms, p) }

func group(recs []Rec, kind string) []*Stat {
	by := map[string]*Stat{}
	var order []string
	for _, r := range recs {
		if r.Kind != kind || !r.HasMs {
			continue
		}
		st, ok := by[r.Name]
		if !ok {
			st = &Stat{Name: r.Name, Sum: map[string]float64{}}
			by[r.Name] = st
			order = append(order, r.Name)
		}
		st.Ms = append(st.Ms, r.Ms)
		for k, v := range r.F {
			st.Sum[k] += v
		}
	}
	out := make([]*Stat, 0, len(order))
	for _, n := range order {
		out = append(out, by[n])
	}
	// slowest first (p95), then by name
	sort.SliceStable(out, func(i, j int) bool {
		a, b := out[i].P(95), out[j].P(95)
		if a != b {
			return a > b
		}
		return out[i].Name < out[j].Name
	})
	return out
}

// FrameStat sums a window's 10-second frame summaries.
type FrameStat struct {
	Window                  string
	Frames, Dropped, Scroll float64
	P50s, P95s, P99s, SP95s []float64
	Max                     float64
}

func frames(recs []Rec) []*FrameStat {
	by := map[string]*FrameStat{}
	for _, r := range recs {
		if r.Kind != "frames" {
			continue
		}
		f, ok := by[r.Name]
		if !ok {
			f = &FrameStat{Window: r.Name}
			by[r.Name] = f
		}
		f.Frames += r.F["frames"]
		f.Dropped += r.F["dropped"]
		f.Scroll += r.F["scroll_frames"]
		f.P50s = append(f.P50s, r.F["p50"])
		f.P95s = append(f.P95s, r.F["p95"])
		f.P99s = append(f.P99s, r.F["p99"])
		if r.F["scroll_frames"] > 0 {
			f.SP95s = append(f.SP95s, r.F["scroll_p95"])
		}
		f.Max = math.Max(f.Max, r.F["max"])
	}
	var out []*FrameStat
	for _, f := range by {
		out = append(out, f)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Window < out[j].Window })
	return out
}

// AggStat merges the `agg` summaries of a repeated timing (thumbnails, opening songs…).
type AggStat struct {
	Name       string
	Count, Sum float64
	P95s       []float64
	Max        float64
}

func aggs(recs []Rec) []*AggStat {
	by := map[string]*AggStat{}
	for _, r := range recs {
		if r.Kind != "agg" {
			continue
		}
		a, ok := by[r.Name]
		if !ok {
			a = &AggStat{Name: r.Name}
			by[r.Name] = a
		}
		a.Count += r.F["count"]
		a.Sum += r.F["avg"] * r.F["count"]
		a.P95s = append(a.P95s, r.F["p95"])
		a.Max = math.Max(a.Max, r.F["max"])
	}
	var out []*AggStat
	for _, a := range by {
		out = append(out, a)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name < out[j].Name })
	return out
}

func counts(recs []Rec) map[string]float64 {
	out := map[string]float64{}
	for _, r := range recs {
		if r.Kind == "count" {
			out[r.Name] += r.F["count"]
		}
	}
	return out
}

// Memory is the process's memory over the log.
type Memory struct {
	Samples                  int
	First, Last, PeakPrivate float64
	PeakWS                   float64
	// The Task Manager's number (`tm_mb`: private working set of Bakin's processes), when the
	// log has it (since 2026-12-09; `private_mb` is the committed memory, always more).
	TMSamples       int
	TMFirst, TMLast float64
	TMPeak          float64
	// SlopePerHour is the pooled within-session trend (MB/h); NaN when the sessions' samples
	// cover less than [TrendMinHours] together: a few minutes say nothing about a leak.
	SlopePerHour float64
	// SpanHours: how much time the sessions' samples cover together (what the trend rests on).
	SpanHours float64
}

// TrendMinHours: under this much sampled time (summed over the sessions) there is no trend.
const TrendMinHours = 10.0 / 60

func memory(recs []Rec) Memory {
	var m Memory
	// The trend is one least-squares line through every session at once, each with its own
	// level (a restart starts low again): the sessions' Σdx·dy over their Σdx². Averaging each
	// session's own slope (the old way) let a session with two samples a second apart (the one
	// taken when quitting or closing the mini) print «+64297.7 MB/h» (2026-12-09, QA C1034).
	var sxy, sxx float64
	var xs, ys []float64
	closeSession := func() {
		if len(xs) >= 2 {
			a, b := moments(xs, ys)
			sxy += a
			sxx += b
			m.SpanHours += xs[len(xs)-1] - xs[0]
		}
		xs, ys = nil, nil
	}
	for _, r := range recs {
		if r.Kind == "session" && r.Name == "on" {
			closeSession()
		}
		if r.Kind != "memory" {
			continue
		}
		p, ws := r.F["private_mb"], r.F["ws_mb"]
		m.PeakPrivate = math.Max(m.PeakPrivate, p)
		m.PeakWS = math.Max(m.PeakWS, math.Max(ws, r.F["peak_ws_mb"]))
		if tm, ok := r.F["tm_mb"]; ok && r.Name == "process" {
			if m.TMSamples == 0 {
				m.TMFirst = tm
			}
			m.TMLast = tm
			m.TMPeak = math.Max(m.TMPeak, tm)
			m.TMSamples++
		}
		if r.Name != "process" {
			continue
		}
		if m.Samples == 0 {
			m.First = p
		}
		m.Last = p
		m.Samples++
		// t is unix ms: hours
		xs = append(xs, r.T/3_600_000)
		ys = append(ys, p)
	}
	closeSession()
	m.SlopePerHour = math.NaN()
	if sxx > 0 && m.SpanHours >= TrendMinHours {
		m.SlopePerHour = sxy / sxx
	}
	return m
}

// moments of one session: Σ(x-x̄)(y-ȳ) and Σ(x-x̄)², centred on the first x first (unix hours
// are big numbers, their squares lose the detail).
func moments(xs, ys []float64) (sxy, sxx float64) {
	var mx, my float64
	for i := range xs {
		mx += xs[i] - xs[0]
		my += ys[i]
	}
	n := float64(len(xs))
	mx, my = mx/n, my/n
	for i := range xs {
		dx := xs[i] - xs[0] - mx
		sxy += dx * (ys[i] - my)
		sxx += dx * dx
	}
	return sxy, sxx
}

// slope of the least-squares line through (xs, ys); 0 with fewer than two points.
func slope(xs, ys []float64) float64 {
	if len(xs) < 2 {
		return 0
	}
	sxy, sxx := moments(xs, ys)
	if sxx == 0 {
		return 0
	}
	return sxy / sxx
}

// trend says the memory's trend, or why there is none.
func trend(m Memory) string {
	if math.IsNaN(m.SlopePerHour) {
		return fmt.Sprintf("tendencia – (%.0f min de muestras; hacen falta %.0f)", m.SpanHours*60, TrendMinHours*60)
	}
	return fmt.Sprintf("tendencia %+.1f MB/h (en %.0f min de muestras)", m.SlopePerHour, m.SpanHours*60)
}

func ms(x float64) string {
	if math.IsNaN(x) {
		return "–"
	}
	if x >= 1000 {
		return fmt.Sprintf("%.2f s", x/1000)
	}
	return fmt.Sprintf("%.1f ms", x)
}

// Report writes the summary of recs.
func Report(w io.Writer, recs []Rec) {
	sessions := 0
	for _, r := range recs {
		if r.Kind == "session" && r.Name == "on" {
			sessions++
		}
	}
	fmt.Fprintf(w, "Bakin · telemetría de rendimiento: %d registros, %d sesiones\n", len(recs), sessions)
	if len(recs) == 0 {
		return
	}
	tw := tabwriter.NewWriter(w, 2, 4, 2, ' ', 0)
	section := func(title string) {
		tw.Flush()
		fmt.Fprintf(w, "\n== %s ==\n", title)
	}

	section("Arranque (desde que arranca el proceso)")
	fmt.Fprintln(tw, "etapa\tveces\tmediana\tp95\túltima")
	for _, st := range orderedStartup(group(recs, "startup")) {
		fmt.Fprintf(tw, "%s\t%d\t%s\t%s\t%s\n", st.Name, len(st.Ms), ms(st.P(50)), ms(st.P(95)), ms(st.Ms[len(st.Ms)-1]))
	}
	if lib := lastOf(recs, "startup", "library_ready"); lib != nil {
		fmt.Fprintf(tw, "biblioteca\t%.0f elementos\t%.0f temas\t%.0f imágenes\t\n", lib.F["items"], lib.F["songs"], lib.F["pictures"])
	}

	section("Pantallas: primera pintura y contenido listo (las más lentas primero)")
	ready := map[string]*Stat{}
	for _, st := range group(recs, "ready") {
		ready[st.Name] = st
	}
	fmt.Fprintln(tw, "pantalla\tveces\tpintura p50\tp95\tlista p50\tp95\tfilas (prom.)")
	for _, st := range group(recs, "screen") {
		rp50, rp95, rows := math.NaN(), math.NaN(), math.NaN()
		if r, ok := ready[st.Name]; ok {
			rp50, rp95 = r.P(50), r.P(95)
			rows = r.Sum["rows"] / float64(len(r.Ms))
		}
		fmt.Fprintf(tw, "%s\t%d\t%s\t%s\t%s\t%s\t%s\n", st.Name, len(st.Ms), ms(st.P(50)), ms(st.P(95)), ms(rp50), ms(rp95), num(rows))
	}

	section("Búsqueda: de la última tecla a los resultados en pantalla (incluye la espera de 250 ms)")
	fmt.Fprintln(tw, "dónde\tveces\tp50\tp95\tmáx\tlargo prom.")
	for _, st := range group(recs, "search") {
		fmt.Fprintf(tw, "%s\t%d\t%s\t%s\t%s\t%s\n", st.Name, len(st.Ms), ms(st.P(50)), ms(st.P(95)), ms(maxOf(st.Ms)), num(st.Sum["len"]/float64(len(st.Ms))))
	}
	for _, st := range group(recs, "list") {
		fmt.Fprintf(tw, "  leer %s\t%d\t%s\t%s\t%s\t\n", st.Name, len(st.Ms), ms(st.P(50)), ms(st.P(95)), ms(maxOf(st.Ms)))
	}

	section("Cuadros por ventana (trabajo de cada cuadro, resúmenes cada 10 s)")
	fmt.Fprintln(tw, "ventana\tcuadros\tp50 (med.)\tp95 (med.)\tp99 (peor)\tmáx\tperdidos\tscroll p95 (med.)")
	for _, f := range frames(recs) {
		drop := 0.0
		if f.Frames > 0 {
			drop = 100 * f.Dropped / f.Frames
		}
		fmt.Fprintf(tw, "%s\t%.0f\t%s\t%s\t%s\t%s\t%.0f (%.1f %%)\t%s\n", f.Window, f.Frames, ms(Pct(f.P50s, 50)), ms(Pct(f.P95s, 50)), ms(maxOf(f.P99s)), ms(f.Max), f.Dropped, drop, ms(Pct(f.SP95s, 50)))
	}

	section("Reproductor")
	for _, st := range group(recs, "player") {
		fmt.Fprintf(tw, "%s\t%d\tp50 %s\tp95 %s\tmáx %s\n", st.Name, len(st.Ms), ms(st.P(50)), ms(st.P(95)), ms(maxOf(st.Ms)))
	}
	c := counts(recs)
	fmt.Fprintf(tw, "cortes (underruns)\t%.0f\t\t\t\n", c["player.underrun"])

	section("Trabajo largo y pedidos")
	fmt.Fprintln(tw, "qué\tveces\tp50\tp95\tmáx\tdetalle")
	for _, kind := range []string{"work", "request"} {
		for _, st := range group(recs, kind) {
			fmt.Fprintf(tw, "%s\t%d\t%s\t%s\t%s\t%s\n", st.Name, len(st.Ms), ms(st.P(50)), ms(st.P(95)), ms(maxOf(st.Ms)), stages(st))
		}
	}
	for _, a := range aggs(recs) {
		avg := math.NaN()
		if a.Count > 0 {
			avg = a.Sum / a.Count
		}
		fmt.Fprintf(tw, "%s\t%.0f\tprom. %s\t%s\t%s\t(p95: peor resumen)\n", a.Name, a.Count, ms(avg), ms(maxOf(a.P95s)), ms(a.Max))
	}

	section("Memoria (cada 60 s)")
	m := memory(recs)
	fmt.Fprintf(tw, "muestras\t%d\n", m.Samples)
	fmt.Fprintf(tw, "privada (comprometida)\tprimera %.1f MB\túltima %.1f MB\tpico %.1f MB\t%s\n", m.First, m.Last, m.PeakPrivate, trend(m))
	fmt.Fprintf(tw, "conjunto de trabajo\tpico %.1f MB\t\t\t\n", m.PeakWS)
	if m.TMSamples > 0 {
		fmt.Fprintf(tw, "Administrador de tareas\tprimera %.1f MB\túltima %.1f MB\tpico %.1f MB\t(lo que cuentan los presupuestos)\n", m.TMFirst, m.TMLast, m.TMPeak)
	} else {
		fmt.Fprintln(tw, "Administrador de tareas\t–\t(«privada» es la memoria comprometida: más de lo que muestra el Administrador)\t\t")
	}

	section("Acciones lentas (más de 100 ms)")
	slow := group(recs, "slow")
	if len(slow) == 0 {
		fmt.Fprintln(tw, "ninguna")
	} else {
		fmt.Fprintln(tw, "acción\tveces\tp50\tp95\tmáx")
	}
	for _, st := range slow {
		fmt.Fprintf(tw, "%s\t%d\t%s\t%s\t%s\n", st.Name, len(st.Ms), ms(st.P(50)), ms(st.P(95)), ms(maxOf(st.Ms)))
	}
	tw.Flush()
}

func orderedStartup(st []*Stat) []*Stat {
	rank := map[string]int{"main": 0, "library_ready": 1, "window_open": 2, "first_render": 3}
	sort.SliceStable(st, func(i, j int) bool {
		a, ok := rank[st[i].Name]
		if !ok {
			a = 99
		}
		b, ok := rank[st[j].Name]
		if !ok {
			b = 99
		}
		return a < b
	})
	return st
}

func lastOf(recs []Rec, kind, name string) *Rec {
	for i := len(recs) - 1; i >= 0; i-- {
		if recs[i].Kind == kind && recs[i].Name == name {
			return &recs[i]
		}
	}
	return nil
}

func stages(st *Stat) string {
	var parts []string
	n := float64(len(st.Ms))
	for _, k := range []string{"prepare_ms", "download_ms", "post_ms"} {
		if v, ok := st.Sum[k]; ok {
			parts = append(parts, fmt.Sprintf("%s %s", strings.TrimSuffix(k, "_ms"), ms(v/n)))
		}
	}
	if v, ok := st.Sum["items"]; ok {
		parts = append(parts, fmt.Sprintf("%.0f elementos (prom.)", v/n))
	}
	if v, ok := st.Sum["files"]; ok {
		parts = append(parts, fmt.Sprintf("%.0f archivos", v))
	}
	return strings.Join(parts, ", ")
}

func num(x float64) string {
	if math.IsNaN(x) || math.IsInf(x, 0) {
		return "–"
	}
	return fmt.Sprintf("%.0f", x)
}

// Metrics are the numbers compared between two logs (lower is better).
func Metrics(recs []Rec) map[string]float64 {
	out := map[string]float64{}
	for _, st := range group(recs, "startup") {
		out["arranque "+st.Name+" (mediana)"] = st.P(50)
	}
	for _, kind := range []string{"screen", "ready", "search", "work", "request", "player", "list"} {
		for _, st := range group(recs, kind) {
			out[kind+" "+st.Name+" p95"] = st.P(95)
		}
	}
	for _, f := range frames(recs) {
		out["cuadros "+f.Window+" p95"] = Pct(f.P95s, 50)
		if f.Frames > 0 {
			out["cuadros "+f.Window+" % perdidos"] = 100 * f.Dropped / f.Frames
		}
	}
	m := memory(recs)
	if m.Samples > 0 {
		out["memoria privada pico (MB)"] = m.PeakPrivate
	}
	return out
}

// Regression is a metric that got worse.
type Regression struct {
	Name        string
	Before, Now float64
}

// Compare lists what got at least 20 % worse (and by more than a small absolute amount).
func Compare(before, now []Rec) []Regression {
	b, n := Metrics(before), Metrics(now)
	var out []Regression
	for k, nv := range n {
		bv, ok := b[k]
		if !ok || math.IsNaN(bv) || math.IsNaN(nv) {
			continue
		}
		floor := 5.0 // ms, MB or percentage points
		if nv > bv*1.2 && nv-bv > floor {
			out = append(out, Regression{k, bv, nv})
		}
	}
	sort.Slice(out, func(i, j int) bool {
		return out[i].Now/math.Max(out[i].Before, 1e-9) > out[j].Now/math.Max(out[j].Before, 1e-9)
	})
	return out
}

func defaultPath() string {
	base := os.Getenv("LOCALAPPDATA")
	if base == "" {
		base = filepath.Join(os.Getenv("USERPROFILE"), "AppData", "Local")
	}
	return filepath.Join(base, "BakinData", "logs", "perf.jsonl")
}

func main() {
	prev := flag.String("prev", "", "un perf.jsonl anterior, para ver qué empeoró")
	noRot := flag.Bool("no-rotated", false, "no leer las copias rotadas (.1 … .3)")
	flag.Parse()
	path := defaultPath()
	if flag.NArg() > 0 {
		path = flag.Arg(0)
	}
	recs, err := Load(path, !*noRot)
	if err != nil {
		fmt.Fprintln(os.Stderr, "perfreport:", err, "(¿la telemetría está prendida en Configuración › General › Desarrollo?)")
		os.Exit(1)
	}
	Report(os.Stdout, recs)
	if *prev != "" {
		old, err := Load(*prev, !*noRot)
		if err != nil {
			fmt.Fprintln(os.Stderr, "perfreport:", err)
			os.Exit(1)
		}
		fmt.Printf("\n== Contra %s ==\n", *prev)
		regs := Compare(old, recs)
		if len(regs) == 0 {
			fmt.Println("nada empeoró más de un 20 %")
		}
		tw := tabwriter.NewWriter(os.Stdout, 2, 4, 2, ' ', 0)
		for _, r := range regs {
			fmt.Fprintf(tw, "PEOR\t%s\t%.1f → %.1f\t(+%.0f %%)\n", r.Name, r.Before, r.Now, 100*(r.Now/r.Before-1))
		}
		tw.Flush()
	}
}
