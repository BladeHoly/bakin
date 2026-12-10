package main

import (
	"bytes"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"image"
	"image/color"
	"image/png"
	"math"
	"os"
	"path/filepath"
	"strings"
)

// The generated library both apps read (never the user's files, never real cover art): songs as
// silent WAVs with made-up tags (like tools/genmusic) and abstract pictures, plus the saved answers
// that stand in for the network (the smoke's fakes: catalogue, Spotify, Wallhaven, «GitHub»).

var (
	songTitles = []string{"Luces de la avenida", "Marea baja", "Verano en Quilmes", "Ruido blanco", "Cosas que no dijimos", "Kilómetro cero",
		"Canción para nadie", "Viento norte", "Noche larga", "Costa lejana", "Postal de enero", "Ruta del sur", "Alba sin nombre",
		"Sombra de cristal", "Río en calma", "Fuego de papel", "Calle del puerto", "Cielo dormido", "Tarde de lluvia", "Lluvia lejana"}
	songArtists = []string{"Los Faroles", "Clara Ríos", "Banda Sintética", "Orquesta del Sur", "Mateo Vidal", "Lucía Méndez"}
	songAlbums  = []string{"Noches largas", "Costa", "Postales", "Estática", "Antes del alba", "Ruta 3"}
)

type seeded struct {
	Lib          string // the library folder (every copy's out_dir)
	Empty        string // an empty one (the empty states)
	Fixtures     string // BAKIN_NET_FIXTURES
	FakeCat      string
	FakeSpotify  string
	FakeWhNative string
	FakeWhWeb    string
	FakeAnalyze  string
}

func (s *seeded) lib(st *state) string {
	if st.Env["B13_EMPTY_LIB"] == "1" {
		return s.Empty
	}
	if st.OwnLib {
		return "own"
	}
	return s.Lib
}

// ownLib copies the library into the copy's folder (states that download into it).
func ownLib(home string, s *seeded) (string, error) {
	dst := filepath.Join(home, "_lib")
	err := filepath.WalkDir(s.Lib, func(p string, d os.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(s.Lib, p)
		t := filepath.Join(dst, rel)
		if d.IsDir() {
			return os.MkdirAll(t, 0o755)
		}
		b, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		return os.WriteFile(t, b, 0o644)
	})
	return dst, err
}

func seed(root string) (*seeded, error) {
	s := &seeded{
		Lib:          filepath.Join(root, "_seed", "lib"),
		Empty:        filepath.Join(root, "_seed", "empty"),
		Fixtures:     filepath.Join(root, "_seed", "net-fixtures"),
		FakeCat:      filepath.Join(root, "_seed", "fake-ytmusic.json"),
		FakeSpotify:  filepath.Join(root, "_seed", "fake-spotify.html"),
		FakeWhNative: filepath.Join(root, "_seed", "fake-wallhaven-native.json"),
		FakeWhWeb:    filepath.Join(root, "_seed", "fake-wallhaven-web.json"),
		FakeAnalyze:  filepath.Join(root, "_seed", "fake-analyze.json"),
	}
	music := filepath.Join(s.Lib, "Música")
	walls := filepath.Join(s.Lib, "Wallhaven")
	for _, d := range []string{music, walls, s.Fixtures, s.Empty} {
		if err := os.MkdirAll(d, 0o755); err != nil {
			return nil, err
		}
	}
	if err := os.WriteFile(filepath.Join(music, ".bakin-media.json"), []byte(`{"preset": "Música"}`), 0o644); err != nil {
		return nil, err
	}
	if err := os.WriteFile(filepath.Join(walls, ".bakin-media.json"), []byte(`{"preset": "Wallhaven", "source": "wallhaven.cc", "created": "2026-11-01T12:00:00Z"}`), 0o644); err != nil {
		return nil, err
	}
	// 40 songs, 2–5 minutes each (2 kHz, 8-bit: small files, real durations)
	for i := 0; i < 40; i++ {
		title := songTitles[i%len(songTitles)]
		if i >= len(songTitles) {
			title += " (en vivo)"
		}
		artist := songArtists[i%len(songArtists)]
		alb := songAlbums[(i/4)%len(songAlbums)]
		secs := 130 + (i*37)%190
		name := fmt.Sprintf("%s - %s.wav", artist, title)
		p := filepath.Join(music, name)
		if _, err := os.Stat(p); err == nil {
			continue
		}
		if err := os.WriteFile(p, wav(title, artist, alb, secs), 0o644); err != nil {
			return nil, err
		}
	}
	// 24 wallpapers (16:9, a few 16:10 and portrait), abstract gradients
	ids := []string{}
	for i := 0; i < 24; i++ {
		id := fmt.Sprintf("b13%03x", 0x100+i*37)
		ids = append(ids, id)
		w, h := 1920, 1080
		switch i % 6 {
		case 2:
			w, h = 1920, 1200
		case 5:
			w, h = 1080, 1920
		}
		p := filepath.Join(walls, "wallhaven-"+id+".png")
		if _, err := os.Stat(p); err == nil {
			continue
		}
		if err := writePNGFast(p, abstract(w/2, h/2, i)); err != nil {
			return nil, err
		}
	}
	// the saved network answers
	type item map[string]any
	var nat, web []item
	for i := 0; i < 24; i++ {
		id := fmt.Sprintf("fake%02d", i)
		thumb := abstract(300, 200, 100+i)
		var buf bytes.Buffer
		_ = png.Encode(&buf, thumb)
		if err := os.WriteFile(filepath.Join(s.Fixtures, id+".jpg"), buf.Bytes(), 0o644); err != nil {
			return nil, err
		}
		full := abstract(1200, 675, 100+i)
		if err := writePNGFast(filepath.Join(s.Fixtures, "wallhaven-"+id+".png"), full); err != nil {
			return nil, err
		}
		w, h := 2400, 1350
		if i%3 == 0 {
			w, h = 1920, 1200
		}
		meta, _ := json.Marshal(map[string]any{"data": map[string]any{"id": id, "path": "https://w.wallhaven.cc/full/fa/wallhaven-" + id + ".png",
			"resolution": fmt.Sprintf("%dx%d", w, h), "dimension_x": w, "dimension_y": h, "tags": []map[string]string{{"name": "abstracto"}, {"name": "Azul"}}}})
		if err := os.WriteFile(filepath.Join(s.Fixtures, id), meta, 0o644); err != nil {
			return nil, err
		}
		base := item{"id": id, "url": "", "path": "https://w.wallhaven.cc/full/fa/wallhaven-" + id + ".png", "width": w, "height": h,
			"resolution": fmt.Sprintf("%dx%d", w, h), "ratio": "1.78", "file_size": 1000000, "file_type": "image/png", "purity": "sfw",
			"category": "general", "colors": []string{}, "have": i == 3}
		n := item{}
		wb := item{}
		for k, v := range base {
			n[k], wb[k] = v, v
		}
		n["thumb"], n["small"] = "https://th.wallhaven.cc/small/fa/"+id+".jpg", "https://th.wallhaven.cc/small/fa/"+id+".jpg"
		uri := "data:image/png;base64," + base64.StdEncoding.EncodeToString(buf.Bytes())
		wb["thumb"], wb["small"] = uri, uri
		wb["path"] = uri
		nat, web = append(nat, n), append(web, wb)
	}
	page := func(items []item) []byte {
		b, _ := json.Marshal(map[string]any{"items": items, "page": 1, "last_page": 1, "total": len(items), "seed": nil})
		return b
	}
	files := map[string][]byte{
		s.FakeWhNative: page(nat),
		s.FakeWhWeb:    page(web),
		s.FakeCat: []byte(`{"search": {"songs": [{"resultType": "song", "videoId": "aaaaaaaaaaa", "title": "Tema de prueba", "artists": [{"name": "Artista de prueba"}], "album": {"name": "Disco de prueba"}, "duration_seconds": 180, "isAvailable": true}, {"resultType": "song", "videoId": "bbbbbbbbbbb", "title": "Otro tema", "artists": [{"name": "Artista de prueba"}], "duration_seconds": 200}], "albums": [{"resultType": "album", "browseId": "MPREb_prueba", "title": "Disco de prueba", "type": "Album", "year": "2026", "artists": [{"name": "Artista de prueba"}], "playlistId": "OLAK5uy_prueba"}]},` +
			` "album": {"title": "Disco de prueba", "type": "Album", "year": "2026", "artists": [{"name": "Artista de prueba"}], "audioPlaylistId": "OLAK5uy_prueba", "tracks": [{"videoId": "ccccccccccc", "title": "Pista uno", "artists": [{"name": "Artista de prueba"}]}, {"videoId": "ddddddddddd", "title": "Pista dos", "artists": [{"name": "Artista de prueba"}]}]},` +
			` "queries": {"zzqx nada": {}}, "errors": {"bloqueo": "Server returned HTTP 429: Too Many Requests."}}`),
		s.FakeSpotify: []byte(`<script id="__NEXT_DATA__" type="application/json">{"props": {"pageProps": {"state": {"data": {"entity": {"type": "album", "name": "Lista de prueba", "trackList": [{"title": "Tema de prueba", "subtitle": "Artista de prueba", "duration": 180000}, {"title": "Algo que no existe", "subtitle": "Nadie", "duration": 90000}]}}}}}}</script>`),
		s.FakeAnalyze: []byte(`{"title": "Video de prueba", "uploader": "Canal", "duration": 200, "extractor_key": "Generic", "categories": ["Gaming"], "formats": [{"vcodec": "avc1", "acodec": "none", "height": 1080}, {"vcodec": "none", "acodec": "opus", "abr": 130}]}`),
	}
	for p, b := range files {
		if err := os.WriteFile(p, b, 0o644); err != nil {
			return nil, err
		}
	}
	return s, nil
}

// abstract: soft overlapping colour fields, different for each n (never a photo).
func abstract(w, h, n int) *image.NRGBA {
	img := image.NewNRGBA(image.Rect(0, 0, w, h))
	hue := float64(n*47%360) / 360
	c1 := hsv(hue, 0.55, 0.75)
	c2 := hsv(math.Mod(hue+0.33, 1), 0.6, 0.35)
	cx, cy := float64(w)*(0.3+0.4*math.Mod(float64(n)*0.37, 1)), float64(h)*(0.3+0.4*math.Mod(float64(n)*0.61, 1))
	r := math.Hypot(float64(w), float64(h)) / 1.6
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			t := math.Min(1, math.Hypot(float64(x)-cx, float64(y)-cy)/r)
			wave := 0.08 * math.Sin(float64(x+y*2)/float64(w)*6.28*1.5+float64(n))
			t = math.Max(0, math.Min(1, t+wave))
			img.SetNRGBA(x, y, color.NRGBA{lerp(c1.R, c2.R, t), lerp(c1.G, c2.G, t), lerp(c1.B, c2.B, t), 255})
		}
	}
	return img
}

func lerp(a, b uint8, t float64) uint8 { return uint8(float64(a)*(1-t) + float64(b)*t) }

func hsv(h, s, v float64) color.NRGBA {
	i := math.Floor(h * 6)
	f := h*6 - i
	p, q, t := v*(1-s), v*(1-f*s), v*(1-(1-f)*s)
	var r, g, b float64
	switch int(i) % 6 {
	case 0:
		r, g, b = v, t, p
	case 1:
		r, g, b = q, v, p
	case 2:
		r, g, b = p, v, t
	case 3:
		r, g, b = p, q, v
	case 4:
		r, g, b = t, p, v
	default:
		r, g, b = v, p, q
	}
	return color.NRGBA{uint8(r * 255), uint8(g * 255), uint8(b * 255), 255}
}

func writePNGFast(p string, img image.Image) error {
	var buf bytes.Buffer
	if err := (&png.Encoder{CompressionLevel: png.BestSpeed}).Encode(&buf, img); err != nil {
		return err
	}
	return os.WriteFile(p, buf.Bytes(), 0o644)
}

// wav: `secs` of silence, 2 kHz mono 8-bit, with a LIST/INFO chunk (INAM, IART, IPRD).
func wav(title, artist, alb string, secs int) []byte {
	const rate = 2000
	info := new(bytes.Buffer)
	info.WriteString("INFO")
	for _, kv := range [][2]string{{"INAM", title}, {"IART", artist}, {"IPRD", alb}} {
		v := append([]byte(kv[1]), 0)
		if len(v)%2 == 1 {
			v = append(v, 0)
		}
		info.WriteString(kv[0])
		binary.Write(info, binary.LittleEndian, uint32(len(v)))
		info.Write(v)
	}
	data := bytes.Repeat([]byte{128}, rate*secs)
	b := new(bytes.Buffer)
	b.WriteString("RIFF")
	binary.Write(b, binary.LittleEndian, uint32(4+8+16+8+info.Len()+8+len(data)))
	b.WriteString("WAVEfmt ")
	binary.Write(b, binary.LittleEndian, uint32(16))
	binary.Write(b, binary.LittleEndian, uint16(1)) // PCM
	binary.Write(b, binary.LittleEndian, uint16(1)) // mono
	binary.Write(b, binary.LittleEndian, uint32(rate))
	binary.Write(b, binary.LittleEndian, uint32(rate))
	binary.Write(b, binary.LittleEndian, uint16(1))
	binary.Write(b, binary.LittleEndian, uint16(8))
	b.WriteString("LIST")
	binary.Write(b, binary.LittleEndian, uint32(info.Len()))
	b.Write(info.Bytes())
	b.WriteString("data")
	binary.Write(b, binary.LittleEndian, uint32(len(data)))
	b.Write(data)
	return b.Bytes()
}

// copyHome makes a fresh test copy's data folder: the library as out_dir, the language, and (the
// native window's own) Apariencia preset; nothing else, so both apps open as on a known day.
func copyHome(home string, lib string, lang, preset string, firstRun bool) error {
	if err := os.RemoveAll(home); err != nil {
		return err
	}
	if err := os.MkdirAll(home, 0o755); err != nil {
		return err
	}
	if firstRun {
		return nil
	}
	settings, _ := json.Marshal(map[string]any{"out_dir": lib, "lang": lang})
	if err := os.WriteFile(filepath.Join(home, "ui-settings.json"), settings, 0o644); err != nil {
		return err
	}
	values := map[string]string{"seenVersion": "9.9.9"}
	if preset != "" {
		values["look.preset"] = strings.ToLower(preset)
	}
	state, _ := json.Marshal(map[string]any{"_v": 1, "values": values})
	return os.WriteFile(filepath.Join(home, "ui-state.json"), state, 0o644)
}
