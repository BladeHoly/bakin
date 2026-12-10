package main

import (
	"bytes"
	"encoding/binary"
	"image"
	"image/png"
	"testing"
)

// The .ico holds every size: BMP entries with a double-height header up to 128, PNG at 256.
func TestPackICO(t *testing.T) {
	var icons []*image.NRGBA
	for _, n := range Sizes {
		icons = append(icons, plate(n))
	}
	ico, err := packICO(icons)
	if err != nil {
		t.Fatal(err)
	}
	le := binary.LittleEndian
	if le.Uint16(ico[2:]) != 1 || int(le.Uint16(ico[4:])) != len(Sizes) {
		t.Fatalf("header %v", ico[:6])
	}
	for i, n := range Sizes {
		e := ico[6+16*i:]
		w := int(e[0])
		if w == 0 {
			w = 256
		}
		size, off := le.Uint32(e[8:]), le.Uint32(e[12:])
		body := ico[off : off+size]
		if w != n {
			t.Errorf("entry %d is %d px, want %d", i, w, n)
		}
		if n == 256 {
			img, err := png.Decode(bytes.NewReader(body))
			if err != nil || img.Bounds().Dx() != 256 {
				t.Errorf("256: %v", err)
			}
			continue
		}
		if int(le.Uint32(body[4:])) != n || int(le.Uint32(body[8:])) != 2*n {
			t.Errorf("%d: header %v", n, body[:12])
		}
		if want := 40 + n*n*4 + (n+31)/32*4*n; len(body) != want {
			t.Errorf("%d: %d bytes, want %d", n, len(body), want)
		}
	}
}

// The plate's corners are see-through and its middle is solid.
func TestPlate(t *testing.T) {
	p := plate(64)
	if p.NRGBAAt(0, 0).A != 0 || p.NRGBAAt(32, 32).A != 255 || p.NRGBAAt(32, 0).A != 255 {
		t.Fatalf("corner %v middle %v edge %v", p.NRGBAAt(0, 0), p.NRGBAAt(32, 32), p.NRGBAAt(32, 0))
	}
}
