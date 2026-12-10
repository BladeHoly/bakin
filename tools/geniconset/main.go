// Command geniconset builds Bakin's icon set from the user's own art.
//
// The art is the user's (Inkscape, assets/brand/Oscuro.svg) and is never redrawn: Inkscape's CLI
// rasterizes it at each exact size, and this tool only lays it on the plate and packs the files.
//
//   - 48 px and up: the whole «Bak», centred on a light rounded-square plate with 12 % margin.
//   - 16, 20, 24, 32 and 40 px: only the «B», cut from the same art (Inkscape renders just its
//     area), 78 % of the plate's height. 40 px is the 32 px slot at 125 % scaling, so it gets the
//     «B» too.
//   - The plate: a soft diagonal gradient #FAF6FF → #E2D6FA, corner radius 22 % of the size.
//
// Output (committed, so a build never needs Inkscape):
//
//	assets/brand/icons/<N>x<N>.png   N = 16 20 24 32 40 48 64 128 256
//	assets/brand/icons/bakin.ico     all nine sizes (BMP up to 128, PNG at 256)
//	extension/icons/icon{16,32,48,128}.png
//	assets/brand/icons/mark/<N>.png  the top bar's mark: the «B» on its plate at 24 logical px
//	                                 for 100 % to 300 % scaling (N = 24 30 36 42 48 60 72), always
//	                                 the «B» (the bar draws the one for the window's scale 1:1)
//
// -marks writes only the top bar's marks (the rest stays as committed).
//
// Regenerate (Windows, Inkscape 1.4 installed; the art's text uses Times New Roman):
//
//	go -C tools/geniconset run . -preview %TEMP%\bakin-icon-preview\icons.png
//
// -preview also writes a sheet with every size on dark (#202020) and light (#F3F3F3), 1:1 and
// enlarged ×4 up to 64 px, to look at before committing.
package main

import (
	"bytes"
	"encoding/binary"
	"flag"
	"fmt"
	"image"
	"image/color"
	"image/draw"
	"image/png"
	"math"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strconv"
)

// Sizes is every size Windows asks a .ico for (100 % to 200 % scaling and the big views).
var Sizes = []int{16, 20, 24, 32, 40, 48, 64, 128, 256}

// MarkSizes is the top bar's 24 px mark at 100, 125, 150, 175, 200, 250 and 300 % scaling.
var MarkSizes = []int{24, 30, 36, 42, 48, 60, 72}

const (
	glyphBelow = 48   // smaller sizes show the «B» alone
	margin     = 0.12 // «Bak»: the plate's margin on each side
	glyphH     = 0.78 // «B»: its height over the plate's
	radius     = 0.22 // the plate's corner radius over its size
	probeW     = 2048 // the probe render that finds the letters
)

var plateFrom, plateTo = color.NRGBA{0xFA, 0xF6, 0xFF, 0xFF}, color.NRGBA{0xE2, 0xD6, 0xFA, 0xFF}

// box is a pixel rectangle of the probe render, [x0, x1) × [y0, y1).
type box struct{ x0, y0, x1, y1 int }

type inkscape struct {
	exe, svg, tmp string
	n             int
	pxPerProbe    float64 // document px (1/96 in) per probe pixel
}

func main() {
	root := flag.String("root", "../..", "the repository's root")
	exe := flag.String("inkscape", `C:\Program Files\Inkscape\bin\inkscape.com`, "Inkscape's CLI")
	preview := flag.String("preview", "", "also write a preview sheet (dark and light) to this PNG")
	marks := flag.Bool("marks", false, "write only the top bar's marks (assets/brand/icons/mark)")
	flag.Parse()
	if err := run(*root, *exe, *preview, *marks); err != nil {
		fmt.Fprintln(os.Stderr, "geniconset:", err)
		os.Exit(1)
	}
}

func run(root, exe, preview string, onlyMarks bool) error {
	svg := filepath.Join(root, "assets", "brand", "Oscuro.svg")
	pageW, err := pageWidthPx(svg)
	if err != nil {
		return err
	}
	tmp, err := os.MkdirTemp("", "geniconset-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(tmp)
	ink := &inkscape{exe: exe, svg: svg, tmp: tmp, pxPerProbe: pageW / probeW}

	probe, err := ink.render(nil, "--export-width="+strconv.Itoa(probeW))
	if err != nil {
		return err
	}
	word, ok := opaqueBox(probe, 0, probe.Bounds().Dx())
	if !ok {
		return fmt.Errorf("%s renders empty", svg)
	}
	glyph, err := firstLetter(probe, word)
	if err != nil {
		return err
	}

	markDir := filepath.Join(root, "assets", "brand", "icons", "mark")
	if err := os.MkdirAll(markDir, 0o755); err != nil {
		return err
	}
	for _, n := range MarkSizes {
		img, err := ink.glyphIcon(n, glyph)
		if err != nil {
			return err
		}
		if err := writePNG(filepath.Join(markDir, fmt.Sprintf("%d.png", n)), img); err != nil {
			return err
		}
	}
	if onlyMarks {
		fmt.Printf("geniconset: %d marks; %s\n", len(MarkSizes), markDir)
		return nil
	}

	icons := map[int]*image.NRGBA{}
	for _, n := range Sizes {
		if icons[n], err = ink.icon(n, word, glyph); err != nil {
			return err
		}
	}

	out := filepath.Join(root, "assets", "brand", "icons")
	if err := os.MkdirAll(out, 0o755); err != nil {
		return err
	}
	var list []*image.NRGBA
	for _, n := range Sizes {
		if err := writePNG(filepath.Join(out, fmt.Sprintf("%dx%d.png", n, n)), icons[n]); err != nil {
			return err
		}
		list = append(list, icons[n])
	}
	ico, err := packICO(list)
	if err != nil {
		return err
	}
	if err := os.WriteFile(filepath.Join(out, "bakin.ico"), ico, 0o644); err != nil {
		return err
	}
	for _, n := range []int{16, 32, 48, 128} {
		if err := writePNG(filepath.Join(root, "extension", "icons", fmt.Sprintf("icon%d.png", n)), icons[n]); err != nil {
			return err
		}
	}
	if preview != "" {
		if err := os.MkdirAll(filepath.Dir(preview), 0o755); err != nil {
			return err
		}
		if err := writePNG(preview, sheet(icons)); err != nil {
			return err
		}
	}
	fmt.Printf("geniconset: %d sizes, «B» below %d px; %s\n", len(Sizes), glyphBelow, out)
	return nil
}

// icon lays the art for size n on its plate.
func (k *inkscape) icon(n int, word, glyph box) (*image.NRGBA, error) {
	if n < glyphBelow {
		return k.glyphIcon(n, glyph)
	}
	var art *image.NRGBA
	var err error
	{
		room := n - 2*int(math.Round(margin*float64(n)))
		side := "--export-width="
		if word.y1-word.y0 > word.x1-word.x0 {
			side = "--export-height="
		}
		art, err = k.render(&word, side+strconv.Itoa(room))
	}
	if err != nil {
		return nil, err
	}
	return onPlate(n, art), nil
}

// glyphIcon is the «B» alone on its plate, at any size.
func (k *inkscape) glyphIcon(n int, glyph box) (*image.NRGBA, error) {
	art, err := k.render(&glyph, "--export-height="+strconv.Itoa(int(math.Round(glyphH*float64(n)))))
	if err != nil {
		return nil, err
	}
	return onPlate(n, art), nil
}

func onPlate(n int, art *image.NRGBA) *image.NRGBA {
	img := plate(n)
	b := art.Bounds()
	over(img, art, (n-b.Dx())/2, (n-b.Dy())/2)
	return img
}

// render runs Inkscape on the art: the whole page, or only the area of `area` (a probe box).
func (k *inkscape) render(area *box, size string) (*image.NRGBA, error) {
	k.n++
	out := filepath.Join(k.tmp, fmt.Sprintf("r%d.png", k.n))
	args := []string{k.svg, "--export-type=png", "--export-filename=" + out, "--export-background-opacity=0", size}
	if area == nil {
		args = append(args, "--export-area-page")
	} else {
		// whole document px, rounded outwards: Inkscape reads decimals in the user's locale
		s := k.pxPerProbe
		args = append(args, fmt.Sprintf("--export-area=%d:%d:%d:%d",
			int(math.Floor(float64(area.x0)*s)), int(math.Floor(float64(area.y0)*s)),
			int(math.Ceil(float64(area.x1)*s)), int(math.Ceil(float64(area.y1)*s))))
	}
	cmd := exec.Command(k.exe, args...)
	msg, err := cmd.CombinedOutput()
	if err != nil {
		return nil, fmt.Errorf("inkscape %v: %v\n%s", args, err, msg)
	}
	f, err := os.Open(out)
	if err != nil {
		return nil, fmt.Errorf("inkscape wrote nothing (%s): %v", bytes.TrimSpace(msg), err)
	}
	defer f.Close()
	src, err := png.Decode(f)
	if err != nil {
		return nil, err
	}
	img := image.NewNRGBA(image.Rect(0, 0, src.Bounds().Dx(), src.Bounds().Dy()))
	draw.Draw(img, img.Bounds(), src, src.Bounds().Min, draw.Src)
	return img, nil
}

// pageWidthPx reads the SVG's width ("512mm") in CSS px.
func pageWidthPx(svg string) (float64, error) {
	data, err := os.ReadFile(svg)
	if err != nil {
		return 0, err
	}
	m := regexp.MustCompile(`<svg[^>]*?\swidth="([0-9.]+)(mm|px|in|cm)?"`).FindSubmatch(data)
	if m == nil {
		return 0, fmt.Errorf("%s: no width on <svg>", svg)
	}
	v, err := strconv.ParseFloat(string(m[1]), 64)
	if err != nil {
		return 0, err
	}
	per := map[string]float64{"": 1, "px": 1, "mm": 96 / 25.4, "cm": 96 / 2.54, "in": 96}[string(m[2])]
	return v * per, nil
}

// opaqueBox is the box of every visible pixel between columns x0 and x1.
func opaqueBox(img *image.NRGBA, x0, x1 int) (box, bool) {
	b := img.Bounds()
	r := box{x0: b.Dx(), y0: b.Dy()}
	found := false
	for y := 0; y < b.Dy(); y++ {
		for x := x0; x < x1; x++ {
			if img.NRGBAAt(x, y).A > 0 {
				found = true
				r.x0, r.x1 = min(r.x0, x), max(r.x1, x+1)
				r.y0, r.y1 = min(r.y0, y), max(r.y1, y+1)
			}
		}
	}
	return r, found
}

// firstLetter is the «B»: from the art's left edge to the first empty column.
func firstLetter(img *image.NRGBA, word box) (box, error) {
	for x := word.x0 + 1; x < word.x1; x++ {
		empty := true
		for y := word.y0; y < word.y1 && empty; y++ {
			empty = img.NRGBAAt(x, y).A == 0
		}
		if empty {
			b, _ := opaqueBox(img, word.x0, x)
			return b, nil
		}
	}
	return box{}, fmt.Errorf("no gap after the first letter")
}

// plate is the rounded square with its gradient, antialiased by its signed distance.
func plate(n int) *image.NRGBA {
	img := image.NewNRGBA(image.Rect(0, 0, n, n))
	size, r := float64(n), radius*float64(n)
	half := size / 2
	for y := 0; y < n; y++ {
		for x := 0; x < n; x++ {
			px, py := float64(x)+0.5, float64(y)+0.5
			qx, qy := math.Abs(px-half)-(half-r), math.Abs(py-half)-(half-r)
			d := math.Hypot(math.Max(qx, 0), math.Max(qy, 0)) + math.Min(math.Max(qx, qy), 0) - r
			cover := math.Min(math.Max(0.5-d, 0), 1)
			if cover == 0 {
				continue
			}
			t := (px + py) / (2 * size)
			lerp := func(a, b uint8) uint8 { return uint8(math.Round(float64(a) + (float64(b)-float64(a))*t)) }
			img.SetNRGBA(x, y, color.NRGBA{lerp(plateFrom.R, plateTo.R), lerp(plateFrom.G, plateTo.G), lerp(plateFrom.B, plateTo.B), uint8(math.Round(255 * cover))})
		}
	}
	return img
}

// over puts src on dst at (ox, oy), straight alpha.
func over(dst, src *image.NRGBA, ox, oy int) {
	b := src.Bounds()
	for y := 0; y < b.Dy(); y++ {
		for x := 0; x < b.Dx(); x++ {
			s := src.NRGBAAt(b.Min.X+x, b.Min.Y+y)
			if s.A == 0 || !(image.Point{ox + x, oy + y}).In(dst.Bounds()) {
				continue
			}
			d := dst.NRGBAAt(ox+x, oy+y)
			sa, da := float64(s.A)/255, float64(d.A)/255
			oa := sa + da*(1-sa)
			mix := func(sc, dc uint8) uint8 {
				return uint8(math.Round((float64(sc)*sa + float64(dc)*da*(1-sa)) / oa))
			}
			dst.SetNRGBA(ox+x, oy+y, color.NRGBA{mix(s.R, d.R), mix(s.G, d.G), mix(s.B, d.B), uint8(math.Round(oa * 255))})
		}
	}
}

func writePNG(path string, img image.Image) error {
	var buf bytes.Buffer
	if err := (&png.Encoder{CompressionLevel: png.BestCompression}).Encode(&buf, img); err != nil {
		return err
	}
	return os.WriteFile(path, buf.Bytes(), 0o644)
}

// packICO writes a .ico: 32-bit BMP entries (with their AND mask) up to 128 px, PNG at 256, the
// way Windows' own icons do (rc.exe, NSIS and LoadImage all read it).
func packICO(icons []*image.NRGBA) ([]byte, error) {
	var dir, data bytes.Buffer
	le := binary.LittleEndian
	binary.Write(&dir, le, [3]uint16{0, 1, uint16(len(icons))})
	offset := 6 + 16*len(icons)
	for _, img := range icons {
		n := img.Bounds().Dx()
		if n != img.Bounds().Dy() || n > 256 {
			return nil, fmt.Errorf("icon %dx%d", n, img.Bounds().Dy())
		}
		var entry []byte
		if n == 256 {
			var buf bytes.Buffer
			if err := png.Encode(&buf, img); err != nil {
				return nil, err
			}
			entry = buf.Bytes()
		} else {
			entry = dib(img)
		}
		side := uint8(n % 256) // 0 means 256
		dir.Write([]byte{side, side, 0, 0})
		binary.Write(&dir, le, [2]uint16{1, 32})
		binary.Write(&dir, le, [2]uint32{uint32(len(entry)), uint32(offset + data.Len())})
		data.Write(entry)
	}
	return append(dir.Bytes(), data.Bytes()...), nil
}

// dib is one BMP icon entry: BITMAPINFOHEADER (double height), BGRA rows bottom-up, AND mask.
func dib(img *image.NRGBA) []byte {
	n := img.Bounds().Dx()
	stride := (n + 31) / 32 * 4
	var b bytes.Buffer
	le := binary.LittleEndian
	binary.Write(&b, le, struct {
		Size                 uint32
		Width, Height        int32
		Planes, BitCount     uint16
		Compression, SizeImg uint32
		XPels, YPels         int32
		Used, Important      uint32
	}{40, int32(n), int32(2 * n), 1, 32, 0, uint32(n*n*4 + stride*n), 0, 0, 0, 0})
	for y := n - 1; y >= 0; y-- {
		for x := 0; x < n; x++ {
			c := img.NRGBAAt(x, y)
			b.Write([]byte{c.B, c.G, c.R, c.A})
		}
	}
	for y := n - 1; y >= 0; y-- {
		row := make([]byte, stride)
		for x := 0; x < n; x++ {
			if img.NRGBAAt(x, y).A == 0 {
				row[x/8] |= 0x80 >> (x % 8)
			}
		}
		b.Write(row)
	}
	return b.Bytes()
}

// sheet is the preview: every size on dark and on light, 1:1 and enlarged ×4 up to 64 px.
func sheet(icons map[int]*image.NRGBA) *image.NRGBA {
	const pad, zoom = 16, 4
	w1, w2 := pad, pad
	for _, n := range Sizes {
		w1 += n + pad
		if n <= 64 {
			w2 += n*zoom + pad
		}
	}
	w := max(w1, w2)
	bandH := pad + 256 + pad + 64*zoom + pad
	img := image.NewNRGBA(image.Rect(0, 0, w, 2*bandH))
	for i, bg := range []color.NRGBA{{0x20, 0x20, 0x20, 0xFF}, {0xF3, 0xF3, 0xF3, 0xFF}} {
		top := i * bandH
		draw.Draw(img, image.Rect(0, top, w, top+bandH), &image.Uniform{bg}, image.Point{}, draw.Src)
		x := pad
		for _, n := range Sizes {
			over(img, icons[n], x, top+pad+(256-n)/2)
			x += n + pad
		}
		x = pad
		for _, n := range Sizes {
			if n > 64 {
				continue
			}
			big := image.NewNRGBA(image.Rect(0, 0, n*zoom, n*zoom))
			for y := 0; y < n*zoom; y++ {
				for xx := 0; xx < n*zoom; xx++ {
					big.SetNRGBA(xx, y, icons[n].NRGBAAt(xx/zoom, y/zoom))
				}
			}
			over(img, big, x, top+pad+256+pad+(64-n)*zoom/2)
			x += n*zoom + pad
		}
	}
	return img
}
