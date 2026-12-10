package main

// The shape of a library like the user's (QA C1030, 2026-12-09: 5185 items, 5181 songs, 2672
// artists, 1426 albums, 4 pictures): `-artists`, `-albums`, `-covers` (an ID3 front cover per
// album, made here: gradients, never a real cover) and `-pictures` (abstract pictures in a
// Wallhaven-like folder of its own).

import (
	"bytes"
	"encoding/binary"
	"fmt"
	"image"
	"image/color"
	"image/jpeg"
	"image/png"
	"math"
	"os"
	"path/filepath"
)

// shape says which artist and album song i of n has: contiguous runs, so there are about
// `artists` artists and `albums` albums (0 keeps genmusic's old names).
type shape struct {
	n, artists, albums int
}

func (s shape) artist(i int) string {
	if s.artists <= 0 {
		return first[i%len(first)] + " " + last[(i/len(first))%len(last)]
	}
	k := i * s.artists / s.n
	name := first[k%len(first)] + " " + last[(k/len(first))%len(last)]
	if k >= len(first)*len(last) {
		name += fmt.Sprintf(" %d", k/(len(first)*len(last))+1)
	}
	return name
}

func (s shape) albumOf(i int) (string, int) {
	if s.albums <= 0 {
		k := (i / 5) % len(album)
		return album[k], k
	}
	k := i * s.albums / s.n
	name := album[k%len(album)]
	if k >= len(album) {
		name += fmt.Sprintf(" %d", k/len(album)+1)
	}
	return name, k
}

// coverPNG: the covers as PNG (`-cover-png`: what some taggers embed, decoded at full size).
var coverPNG bool

// cover is album k's front cover: a px×px JPEG (or PNG) gradient with a circle, seeded by k.
func cover(k, px int) []byte {
	var b bytes.Buffer
	if coverPNG {
		_ = (&png.Encoder{CompressionLevel: png.BestSpeed}).Encode(&b, abstract(px, px, k))
	} else {
		_ = jpeg.Encode(&b, abstract(px, px, k), &jpeg.Options{Quality: 85})
	}
	return b.Bytes()
}

func abstract(w, h, n int) *image.NRGBA {
	img := image.NewNRGBA(image.Rect(0, 0, w, h))
	a, b := hsv(math.Mod(float64(n)*47, 360), 0.6, 0.85), hsv(math.Mod(float64(n)*47+140, 360), 0.7, 0.45)
	cx, cy, r := float64(w)*0.62, float64(h)*0.4, float64(min(w, h))*0.28
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			t := (float64(x)/float64(w) + float64(y)/float64(h)) / 2
			c := color.NRGBA{lerp(a.R, b.R, t), lerp(a.G, b.G, t), lerp(a.B, b.B, t), 255}
			if math.Hypot(float64(x)-cx, float64(y)-cy) < r {
				c = color.NRGBA{lerp(c.R, 255, 0.45), lerp(c.G, 255, 0.45), lerp(c.B, 255, 0.45), 255}
			}
			img.SetNRGBA(x, y, c)
		}
	}
	return img
}

func lerp(a, b uint8, t float64) uint8 { return uint8(float64(a)*(1-t) + float64(b)*t) }

func hsv(h, s, v float64) color.NRGBA {
	c := v * s
	x := c * (1 - math.Abs(math.Mod(h/60, 2)-1))
	m := v - c
	var r, g, b float64
	switch {
	case h < 60:
		r, g = c, x
	case h < 120:
		r, g = x, c
	case h < 180:
		g, b = c, x
	case h < 240:
		g, b = x, c
	case h < 300:
		r, b = x, c
	default:
		r, b = c, x
	}
	return color.NRGBA{uint8((r + m) * 255), uint8((g + m) * 255), uint8((b + m) * 255), 255}
}

// id3 is an ID3v2.4 tag with the title, artist and album (UTF-8) and, given one, a front cover.
func id3(title, artist, alb string, jpg []byte) []byte {
	syncsafe := func(n int) []byte {
		return []byte{byte(n >> 21 & 0x7f), byte(n >> 14 & 0x7f), byte(n >> 7 & 0x7f), byte(n & 0x7f)}
	}
	var frames bytes.Buffer
	frame := func(id string, body []byte) {
		frames.WriteString(id)
		frames.Write(syncsafe(len(body)))
		frames.Write([]byte{0, 0})
		frames.Write(body)
	}
	text := func(s string) []byte { return append([]byte{3}, []byte(s)...) }
	frame("TIT2", text(title))
	frame("TPE1", text(artist))
	frame("TALB", text(alb))
	if jpg != nil {
		var p bytes.Buffer
		p.WriteByte(3)
		if coverPNG {
			p.WriteString("image/png\x00")
		} else {
			p.WriteString("image/jpeg\x00")
		}
		p.WriteByte(3) // front cover
		p.WriteByte(0) // no description
		p.Write(jpg)
		frame("APIC", p.Bytes())
	}
	var b bytes.Buffer
	b.WriteString("ID3")
	b.Write([]byte{4, 0, 0})
	b.Write(syncsafe(frames.Len()))
	b.Write(frames.Bytes())
	return b.Bytes()
}

// withID3 appends an `id3 ` chunk to a RIFF WAVE file and fixes its size.
func withID3(wavBytes, tag []byte) []byte {
	out := append([]byte{}, wavBytes...)
	chunk := new(bytes.Buffer)
	chunk.WriteString("id3 ")
	binary.Write(chunk, binary.LittleEndian, uint32(len(tag)))
	chunk.Write(tag)
	if len(tag)%2 == 1 {
		chunk.WriteByte(0)
	}
	out = append(out, chunk.Bytes()...)
	binary.LittleEndian.PutUint32(out[4:8], uint32(len(out)-8))
	return out
}

// pictures writes n abstract pictures (1920×1080 JPEGs) into <home>/dl/Wallhaven.
func pictures(home string, n int) error {
	if n <= 0 {
		return nil
	}
	dir := filepath.Join(home, "dl", "Wallhaven")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	if err := os.WriteFile(filepath.Join(dir, ".bakin-media.json"), []byte(`{"preset": "Wallhaven"}`), 0o644); err != nil {
		return err
	}
	for i := 0; i < n; i++ {
		var b bytes.Buffer
		if err := jpeg.Encode(&b, abstract(1920, 1080, 1000+i), &jpeg.Options{Quality: 85}); err != nil {
			return err
		}
		if err := os.WriteFile(filepath.Join(dir, fmt.Sprintf("generated-%02d.jpg", i)), b.Bytes(), 0o644); err != nil {
			return err
		}
	}
	return nil
}
