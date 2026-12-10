package main

import (
	"bytes"
	"image"
	"image/color"
	"image/png"
	"os"
)

// Diff is a pair's pixel difference, the same numbers as `bakin-compare diff` (compare.ps1,
// RESULTS-bakin.md): only where something is drawn on either side (a channel more than 8 away
// from the window colour #0d0c14) counts; `DifferentPct` = pixels with a channel more than 24
// apart, `Different1pxPct` = pixels with no pixel of their colour within 1 px on the other side
// (text half a pixel apart is the same text), `MeanDiff` = the mean channel difference.
type Diff struct {
	DifferentPct    float64 `json:"different_pct"`
	Different1pxPct float64 `json:"different_1px_pct"`
	MeanDiff        float64 `json:"mean_diff"`
	DrawnPx         int     `json:"drawn_px"`
	W               int     `json:"w"`
	H               int     `json:"h"`
	SizeMismatch    bool    `json:"size_mismatch,omitempty"`
}

const threshold = 24

type rgb struct{ r, g, b uint8 }

func pixels(img image.Image) ([]rgb, int, int) {
	b := img.Bounds()
	w, h := b.Dx(), b.Dy()
	out := make([]rgb, w*h)
	if n, ok := img.(*image.NRGBA); ok {
		for y := 0; y < h; y++ {
			row := n.Pix[y*n.Stride:]
			for x := 0; x < w; x++ {
				out[y*w+x] = rgb{row[4*x], row[4*x+1], row[4*x+2]}
			}
		}
		return out, w, h
	}
	if n, ok := img.(*image.RGBA); ok {
		for y := 0; y < h; y++ {
			row := n.Pix[y*n.Stride:]
			for x := 0; x < w; x++ {
				out[y*w+x] = rgb{row[4*x], row[4*x+1], row[4*x+2]}
			}
		}
		return out, w, h
	}
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			r, g, bl, _ := img.At(b.Min.X+x, b.Min.Y+y).RGBA()
			out[y*w+x] = rgb{uint8(r >> 8), uint8(g >> 8), uint8(bl >> 8)}
		}
	}
	return out, w, h
}

func ad(a, b uint8) int {
	if a > b {
		return int(a - b)
	}
	return int(b - a)
}

// diffPair compares two PNGs and writes the difference picture to out: red where a channel is
// more than 24 apart, the native picture's drawn parts in dark grey, two-bit palette (small: the
// pair itself is next to it).
func diffPair(nativePNG, webPNG, out string) (Diff, error) {
	a, err := readPNG(nativePNG)
	if err != nil {
		return Diff{}, err
	}
	bimg, err := readPNG(webPNG)
	if err != nil {
		return Diff{}, err
	}
	pa, aw, ah := pixels(a)
	pb, bw, bh := pixels(bimg)
	w, h := max(aw, bw), max(ah, bh)
	black := rgb{0, 0, 0}
	at := func(p []rgb, pw, ph, x, y int) rgb {
		if x < 0 || y < 0 || x >= pw || y >= ph {
			return black
		}
		return p[y*pw+x]
	}
	base := rgb{0x0d, 0x0c, 0x14}
	drawn := func(p rgb) bool {
		return ad(p.r, base.r) > 8 || ad(p.g, base.g) > 8 || ad(p.b, base.b) > 8
	}
	near := func(p []rgb, pw, ph, x, y int, c rgb) bool {
		for dy := -1; dy <= 1; dy++ {
			for dx := -1; dx <= 1; dx++ {
				nx, ny := x+dx, y+dy
				if nx < 0 || ny < 0 {
					continue
				}
				o := at(p, pw, ph, nx, ny)
				if ad(o.r, c.r) <= threshold && ad(o.g, c.g) <= threshold && ad(o.b, c.b) <= threshold {
					return true
				}
			}
		}
		return false
	}
	d := image.NewPaletted(image.Rect(0, 0, w, h), color.Palette{color.RGBA{13, 12, 20, 255}, color.RGBA{48, 48, 58, 255}, color.RGBA{255, 60, 60, 255}})
	var over, region, shifted int
	var sum float64
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			p, q := at(pa, aw, ah, x, y), at(pb, bw, bh, x, y)
			m := max(ad(p.r, q.r), ad(p.g, q.g), ad(p.b, q.b))
			if drawn(p) || drawn(q) {
				region++
				if !near(pb, bw, bh, x, y, p) || !near(pa, aw, ah, x, y, q) {
					shifted++
				}
				sum += float64(ad(p.r, q.r)+ad(p.g, q.g)+ad(p.b, q.b)) / 3
				if m > threshold {
					over++
				}
			}
			if m > threshold {
				d.SetColorIndex(x, y, 2)
			} else if drawn(p) {
				d.SetColorIndex(x, y, 1)
			}
		}
	}
	if out != "" {
		if err := writePNG(out, d); err != nil {
			return Diff{}, err
		}
	}
	r := max(region, 1)
	round := func(v float64) float64 { return float64(int(v*100+0.5)) / 100 }
	return Diff{
		DifferentPct:    round(100 * float64(over) / float64(r)),
		Different1pxPct: round(100 * float64(shifted) / float64(r)),
		MeanDiff:        round(sum / float64(r)),
		DrawnPx:         region, W: w, H: h,
		SizeMismatch: aw != bw || ah != bh,
	}, nil
}

// recompress: the same pixels, opaque RGB at the best compression (the probe's and Chromium's
// PNGs are RGBA at a fast level: about a third smaller; B13 keeps the whole set under ~3 GB).
func recompress(p string) error {
	img, err := readPNG(p)
	if err != nil {
		return err
	}
	if n, ok := img.(*image.NRGBA); ok {
		for i := 3; i < len(n.Pix); i += 4 {
			n.Pix[i] = 255
		}
	} else if n, ok := img.(*image.RGBA); ok {
		for i := 3; i < len(n.Pix); i += 4 {
			n.Pix[i] = 255
		}
	}
	return writePNG(p, img)
}

func readPNG(p string) (image.Image, error) {
	b, err := os.ReadFile(p)
	if err != nil {
		return nil, err
	}
	return png.Decode(bytes.NewReader(b))
}

func writePNG(p string, img image.Image) error {
	var buf bytes.Buffer
	enc := png.Encoder{CompressionLevel: png.BestCompression}
	if err := enc.Encode(&buf, img); err != nil {
		return err
	}
	return os.WriteFile(p, buf.Bytes(), 0o644)
}
