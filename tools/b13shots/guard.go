package main

import (
	"fmt"
	"os"
	"path/filepath"
	"sort"
)

// The smokes' C484 guard: a test copy must never write in the user's real Downloads, Music,
// Pictures or Videos. Names, sizes and times of the top level and one level down, READ ONLY,
// before and after; nothing there is ever modified or deleted.
type folderGuard map[string]string

func userFolders() []string {
	home, _ := os.UserHomeDir()
	var out []string
	for _, n := range []string{"Downloads", "Music", "Pictures", "Videos"} {
		p := filepath.Join(home, n)
		if fi, err := os.Stat(p); err == nil && fi.IsDir() {
			out = append(out, p)
		}
	}
	return out
}

func snapshotUserFolders() folderGuard {
	g := folderGuard{}
	for _, top := range userFolders() {
		g[top] = "folder"
		entries, _ := os.ReadDir(top)
		for _, e := range entries {
			p := filepath.Join(top, e.Name())
			if fi, err := e.Info(); err == nil {
				g[p] = fmt.Sprintf("%d|%d", fi.Size(), fi.ModTime().UnixNano())
			}
			if e.IsDir() {
				sub, _ := os.ReadDir(p)
				for _, c := range sub {
					if fi, err := c.Info(); err == nil {
						g[filepath.Join(p, c.Name())] = fmt.Sprintf("%d|%d", fi.Size(), fi.ModTime().UnixNano())
					}
				}
			}
		}
	}
	return g
}

func (g folderGuard) changed() []string {
	now := snapshotUserFolders()
	var bad []string
	for k, v := range now {
		if old, ok := g[k]; !ok {
			bad = append(bad, "created: "+k)
		} else if old != v {
			bad = append(bad, "changed: "+k)
		}
	}
	for k := range g {
		if _, ok := now[k]; !ok {
			bad = append(bad, "gone: "+k)
		}
	}
	sort.Strings(bad)
	return bad
}
