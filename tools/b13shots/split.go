package main

import (
	"encoding/json"
	"fmt"
	"math"
	"os"
	"path/filepath"
	"regexp"
	"time"
)

// -split N: <out>\SPLIT.json shares the pairs of <out>\index.json among N reviewers, in roughly
// equal parts that keep each screen whole (a state with all its widths, presets and languages;
// the mini menu's frames are one screen). The screens stay in area order, cut where the running
// count is closest to each share's target, so a reviewer gets neighbouring screens.
//
//	go -C tools/b13shots run . -split 3 -out %TEMP%\bakin-b13-final

var frameSuffix = regexp.MustCompile(`-t\d{4}$`)

type screen struct {
	Area   string  `json:"area"`
	Screen string  `json:"screen"`
	Pairs  int     `json:"pairs"`
	Both   int     `json:"with_both_sides"`
	Items  []*pair `json:"items"`
}

type share struct {
	Share   int       `json:"share"`
	Pairs   int       `json:"pairs"`
	Both    int       `json:"with_both_sides"`
	Screens []*screen `json:"screens"`
}

func writeSplit(out string, n int) {
	b, err := os.ReadFile(filepath.Join(out, "index.json"))
	if err != nil {
		fail("split: " + err.Error())
	}
	var idx struct {
		Pairs []*pair `json:"pairs"`
	}
	if err := json.Unmarshal(b, &idx); err != nil {
		fail("split: " + err.Error())
	}
	// the screens, in the index's order (area, then state)
	var screens []*screen
	byKey := map[string]*screen{}
	for _, p := range idx.Pairs {
		name := frameSuffix.ReplaceAllString(p.State, "")
		k := p.Area + "/" + name
		s := byKey[k]
		if s == nil {
			s = &screen{Area: p.Area, Screen: name}
			byKey[k] = s
			screens = append(screens, s)
		}
		s.Items = append(s.Items, p)
		s.Pairs++
		if p.Native != "" && p.Web != "" {
			s.Both++
		}
	}
	total := len(idx.Pairs)
	shares := make([]*share, n)
	for i := range shares {
		shares[i] = &share{Share: i + 1}
	}
	cum, k := 0, 0
	for i, s := range screens {
		// move on to the next share when this screen's end is farther from the target than its start
		target := float64(total) * float64(k+1) / float64(n)
		if k < n-1 && cum > 0 && math.Abs(float64(cum+s.Pairs)-target) > math.Abs(float64(cum)-target) {
			k++
		}
		// never leave a later share empty
		if left := len(screens) - i; n-1-k >= left && k < n-1 {
			k++
		}
		sh := shares[k]
		sh.Screens = append(sh.Screens, s)
		sh.Pairs += s.Pairs
		sh.Both += s.Both
		cum += s.Pairs
	}
	data, _ := json.MarshalIndent(map[string]any{
		"generated": time.Now().Format(time.RFC3339),
		"about":     fmt.Sprintf("B13 final pass: the %d entries of index.json in %d shares for the reviewers, each screen (a state with all its widths, presets and languages; the mini menu's frames mini-menu-abriendo-tNNNN together) in one share, in area order. Paths are relative to this folder. pairs counts every entry; with_both_sides those with a native and a web picture (the rest have one side only: see native_error / web_error / note).", total, n),
		"total":     total,
		"shares":    shares,
	}, "", " ")
	if err := os.WriteFile(filepath.Join(out, "SPLIT.json"), data, 0o644); err != nil {
		fail("split: " + err.Error())
	}
	for _, sh := range shares {
		first, last := sh.Screens[0], sh.Screens[len(sh.Screens)-1]
		fmt.Printf("share %d: %d pairs (%d with both sides), %d screens, %s/%s … %s/%s\n", sh.Share, sh.Pairs, sh.Both, len(sh.Screens), first.Area, first.Screen, last.Area, last.Screen)
	}
}
