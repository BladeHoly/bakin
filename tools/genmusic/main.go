// genmusic makes a generated music library for measuring Bakin (PLAN-1.0 α4 gate: «window ≤ 100
// MB and visible < 1 s with 5200 songs»), never with the user's music: tiny silent WAVs with
// made-up titles, artists and albums in their RIFF INFO tags, inside a test copy's folder.
//
//	go -C tools/genmusic run . -home <BAKIN_HOME> [-n 5200]
//
// It writes <home>/dl/Música/*.wav (+ the `.bakin-media.json` marker that makes it one of Bakin's
// music folders) and <home>/ui-settings.json with `out_dir` = <home>/dl, so a run with
// BAKIN_HOME=<home> (the real index, the default since β B3) reads only these files (without `out_dir` the index would read
// the user's own Downloads). It refuses a home that isn't empty or one of its own.
//
//	go -C tools/genmusic run . -home <BAKIN_HOME> -n 5181 -artists 2672 -albums 1426 -covers 600 -pictures 4
//
// A library shaped like the user's (QA C1030, the smoke's long session): about that many artists
// and albums, an ID3 front cover per album (a generated gradient, `-cover-png` for PNG) and
// abstract pictures in <home>/dl/Wallhaven.
//
//	go -C tools/genmusic run . -home <BAKIN_HOME> -measure <bakin.exe> [-runs 3]
//
// Then opens Bakin on it (BAKIN_MUTE, BAKIN_MEASURE, --quit-after) and prints each run's
// `first_frame_ms` and private working set: the first run builds the index's cache, the next
// ones are the gate's numbers. The window opens without focus, at the bottom of the z-order.
package main

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
)

var (
	adj   = []string{"Luces", "Marea", "Verano", "Ruido", "Cosas", "Kilómetro", "Canción", "Viento", "Noche", "Costa", "Postal", "Ruta", "Alba", "Sombra", "Río", "Fuego", "Calle", "Cielo", "Tarde", "Lluvia"}
	noun  = []string{"de la avenida", "baja", "en Quilmes", "blanco", "que no dijimos", "cero", "para nadie", "norte", "larga", "lejana", "de enero", "del sur", "sin nombre", "de cristal", "en calma", "de papel", "del puerto", "dormida"}
	first = []string{"Los", "Clara", "Banda", "Orquesta", "Mateo", "Lucía", "Grupo", "Dúo", "Sofía", "Tomás", "Coro", "Trío"}
	last  = []string{"Faroles", "Ríos", "Sintética", "del Sur", "Vidal", "Méndez", "Andino", "Paraná", "Luna", "Ferrer", "Estático", "Austral"}
	album = []string{"Noches largas", "Costa", "Postales", "Estática", "Antes del alba", "Ruta 3", "Mar adentro", "Invierno"}
)

const marker = ".genmusic"

func main() {
	home := flag.String("home", "", "the test copy's folder (BAKIN_HOME)")
	n := flag.Int("n", 5200, "how many songs")
	measure := flag.String("measure", "", "bakin.exe to open on it and measure")
	runs := flag.Int("runs", 3, "how many openings to measure")
	at := flag.String("at", "", "where the window opens: x,y in logical px (a second monitor)")
	artists := flag.Int("artists", 0, "about how many artists (0: genmusic's 144 names)")
	albums := flag.Int("albums", 0, "about how many albums (0: genmusic's 8 names)")
	covers := flag.Int("covers", 0, "an ID3 front cover per album, this many px square (0: none)")
	pics := flag.Int("pictures", 0, "abstract pictures in <home>/dl/Wallhaven")
	flag.BoolVar(&coverPNG, "cover-png", false, "the covers as PNG instead of JPEG")
	flag.Parse()
	if *home == "" {
		fmt.Fprintln(os.Stderr, "genmusic: -home is required")
		os.Exit(2)
	}
	if *measure == "" {
		err := generate(*home, *n, shape{n: *n, artists: *artists, albums: *albums}, *covers)
		if err == nil {
			err = pictures(*home, *pics)
		}
		if err != nil {
			fmt.Fprintln(os.Stderr, "genmusic:", err)
			os.Exit(1)
		}
		return
	}
	if err := measureRuns(*home, *measure, *runs, *at); err != nil {
		fmt.Fprintln(os.Stderr, "genmusic:", err)
		os.Exit(1)
	}
}

func generate(home string, n int, sh shape, coverPx int) error {
	if entries, err := os.ReadDir(home); err == nil && len(entries) > 0 {
		if _, err := os.Stat(filepath.Join(home, marker)); err != nil {
			return errors.New("that folder isn't empty and isn't one genmusic made: refusing")
		}
	}
	dir := filepath.Join(home, "dl", "Música")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	if err := os.WriteFile(filepath.Join(home, marker), nil, 0o644); err != nil {
		return err
	}
	if err := os.WriteFile(filepath.Join(dir, ".bakin-media.json"), []byte(`{"preset": "Música"}`), 0o644); err != nil {
		return err
	}
	settings, _ := json.Marshal(map[string]string{"out_dir": filepath.Join(home, "dl")})
	if err := os.WriteFile(filepath.Join(home, "ui-settings.json"), settings, 0o644); err != nil {
		return err
	}
	covers := map[int][]byte{}
	for i := 0; i < n; i++ {
		title := adj[(i/3)%len(adj)] + " " + noun[(i*7+i/len(adj))%len(noun)]
		artist := sh.artist(i)
		alb, k := sh.albumOf(i)
		name := fmt.Sprintf("%05d %s - %s.wav", i, artist, title)
		data := wav(title, artist, alb)
		if coverPx > 0 {
			if covers[k] == nil {
				covers = map[int][]byte{k: cover(k, coverPx)} // one album at a time: songs of an album are contiguous
			}
			data = withID3(data, id3(title, artist, alb, covers[k]))
		}
		if err := os.WriteFile(filepath.Join(dir, name), data, 0o644); err != nil {
			return err
		}
	}
	fmt.Printf("%d songs in %s\n", n, dir)
	return nil
}

// wav: 0.2 s of silence, 8 kHz mono 16-bit, with a LIST/INFO chunk (INAM, IART, IPRD).
func wav(title, artist, alb string) []byte {
	const rate, frames = 8000, 1600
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
	data := make([]byte, frames*2)
	b := new(bytes.Buffer)
	b.WriteString("RIFF")
	binary.Write(b, binary.LittleEndian, uint32(4+8+16+8+info.Len()+8+len(data)))
	b.WriteString("WAVEfmt ")
	binary.Write(b, binary.LittleEndian, uint32(16))
	binary.Write(b, binary.LittleEndian, uint16(1)) // PCM
	binary.Write(b, binary.LittleEndian, uint16(1)) // mono
	binary.Write(b, binary.LittleEndian, uint32(rate))
	binary.Write(b, binary.LittleEndian, uint32(rate*2))
	binary.Write(b, binary.LittleEndian, uint16(2))
	binary.Write(b, binary.LittleEndian, uint16(16))
	b.WriteString("LIST")
	binary.Write(b, binary.LittleEndian, uint32(info.Len()))
	b.Write(info.Bytes())
	b.WriteString("data")
	binary.Write(b, binary.LittleEndian, uint32(len(data)))
	b.Write(data)
	return b.Bytes()
}

func measureRuns(home, exe string, runs int, at string) error {
	if _, err := os.Stat(filepath.Join(home, marker)); err != nil {
		return errors.New("measure only a home genmusic made")
	}
	for r := 1; r <= runs; r++ {
		args := []string{"--size", "1280", "840", "--quit-after", "4500"}
		if xy := strings.Split(at, ","); len(xy) == 2 {
			args = append(args, "--at", xy[0], xy[1])
		}
		cmd := exec.Command(exe, args...)
		cmd.Env = append(os.Environ(), "BAKIN_HOME="+home, "BAKIN_MUTE=1", "BAKIN_MEASURE=1", "BAKIN_NO_ANIM=1")
		var errb bytes.Buffer
		cmd.Stderr = &errb
		if err := cmd.Run(); err != nil {
			return fmt.Errorf("run %d: %v: %s", r, err, errb.String())
		}
		line := ""
		for _, l := range strings.Split(errb.String(), "\n") {
			if strings.Contains(l, "first_frame_ms") {
				line = strings.TrimSpace(l)
			}
		}
		fmt.Printf("run %d: %s\n", r, line)
	}
	return nil
}
