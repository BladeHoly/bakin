package main

import (
	"bufio"
	"encoding/json"
	"os"
	"path/filepath"
	"regexp"
)

// -skip-existing: a picture already on disk is kept unless it failed before (a FAIL line of
// -redo-log, or an error in <out>\_shots.json).
var failedBefore = map[string]bool{}

func loadSkip() {
	if !*flagSkip {
		return
	}
	if *flagRedoLog != "" {
		if f, err := os.Open(*flagRedoLog); err == nil {
			re := regexp.MustCompile(`^FAIL (native|web) ([a-d])/(\S+) (\S+) (\S+) (es|en)`)
			sc := bufio.NewScanner(f)
			sc.Buffer(make([]byte, 1<<20), 1<<20)
			for sc.Scan() {
				if m := re.FindStringSubmatch(sc.Text()); m != nil {
					failedBefore[m[1]+"|"+m[2]+"|"+m[3]+"|"+m[4]+"|"+m[5]+"|"+m[6]] = true
				}
			}
			f.Close()
		}
	}
	var prev []savedShot
	if b, err := os.ReadFile(filepath.Join(*flagOut, "_shots.json")); err == nil {
		_ = json.Unmarshal(b, &prev)
	}
	for _, p := range prev {
		if p.Err != "" {
			failedBefore[p.Side+"|"+p.Area+"|"+p.State+"|"+p.Width+"|"+p.Preset+"|"+p.Lang] = true
		}
	}
}

func skip(side, area, st, width, preset, lang, dest string) bool {
	if !*flagSkip || !fileExists(dest) {
		return false
	}
	k := side + "|" + area + "|" + st + "|" + width + "|" + preset + "|" + lang
	return !failedBefore[k] && !failedBefore[side+"|"+area+"|"+st+"|*|"+preset+"|"+lang]
}
