// bakincheck runs only the checks a change needs (the user, 2026-11-07: not the full smoke after
// every change, and not everything at the very end).
//
//	go -C tools/bakincheck run .            what changed since the last green run (or since main)
//	go -C tools/bakincheck run . -since X   what changed since git ref X
//	go -C tools/bakincheck run . -full      everything: pytest, cargo, the native smoke (before main/release)
//	go -C tools/bakincheck run . -dry       only say what it would run
//	go -C tools/bakincheck run . -clean     free disk: merged agent worktrees, incremental caches
//
// Every run first says how much of C: is free and warns under 40 GB (2026-11-07: agent worktrees
// building GPUI, 10-15 GB each, filled the user's system disk).
//
// What changed decides what runs:
//
//	anything .py under bakin/, tests/, packaging/       → pytest
//	desktop/ui/i18n/en.js, extension JS                  → node --check, geni18n -check (+ pytest: i18n)
//	anything under desktop/ that cargo builds            → cargo test --workspace (+ probe features)
//	desktop/gui, desktop/app, desktop/core, desktop/media,
//	desktop/ui (en.js, tokens, changelog), the catalogue
//	engine (bakin/catalog*.py), the smoke itself         → native smoke
//	only docs/, *.md, research                           → nothing
//
// (The web smoke of the Tauri app went with it in β B3.)
//
// A green run records HEAD in .git/bakin-last-green, so the next run looks only at what came after.
package main

import (
	"bufio"
	"flag"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"time"
)

func main() {
	since := flag.String("since", "", "git ref to compare with (default: the last green run, else main)")
	full := flag.Bool("full", false, "run everything")
	dry := flag.Bool("dry", false, "print the plan, run nothing")
	clean := flag.Bool("clean", false, "remove merged agent worktrees and incremental build caches, then stop")
	flag.Parse()

	root := gitOut("rev-parse", "--show-toplevel")
	if root == "" {
		fail("not inside the Bakin repository")
	}
	must(os.Chdir(root))
	diskReport(root)
	if *clean {
		cleanUp(root)
		diskReport(root)
		return
	}

	base := *since
	if base == "" {
		if b, err := os.ReadFile(filepath.Join(gitOut("rev-parse", "--git-dir"), "bakin-last-green")); err == nil {
			base = strings.TrimSpace(string(b))
		} else {
			base = "main"
		}
	}
	files := changed(base)
	plan := planFor(files, *full)

	fmt.Printf("bakincheck: %d file(s) changed since %s\n", len(files), short(base))
	if len(plan) == 0 {
		fmt.Println("nothing to run (docs only, or no change)")
		record(root)
		return
	}
	for _, s := range plan {
		fmt.Println("  •", s.name)
	}
	if *dry {
		return
	}
	failed := []string{}
	// QA C910: the user's real BakinData is listed before the suites and compared after (read only,
	// packaging/real-data-guard.ps1); any change a test made there fails the run
	snap := filepath.Join(os.TempDir(), fmt.Sprintf("bakin-real-data-%d.json", os.Getpid()))
	guard := filepath.Join("packaging", "real-data-guard.ps1")
	if err := run(".", "pwsh", "-NoProfile", "-File", guard, "-Save", snap); err != nil {
		fail("could not list the real BakinData for the C910 guard: " + err.Error())
	}
	defer os.Remove(snap)
	for _, s := range plan {
		start := time.Now()
		fmt.Printf("\n== %s\n", s.name)
		if err := run(s.dir, s.cmd[0], s.cmd[1:]...); err != nil {
			failed = append(failed, s.name)
			fmt.Printf("✗ %s (%s)\n", s.name, time.Since(start).Round(time.Second))
		} else {
			fmt.Printf("✓ %s (%s)\n", s.name, time.Since(start).Round(time.Second))
		}
	}
	fmt.Println()
	if err := run(".", "pwsh", "-NoProfile", "-File", guard, "-Check", snap); err != nil {
		failed = append(failed, "C910 real BakinData guard")
	}
	if len(failed) > 0 {
		fmt.Printf("\n%d failed: %s\n", len(failed), strings.Join(failed, ", "))
		os.Remove(snap)
		os.Exit(1)
	}
	record(root)
	fmt.Println("\nall green; recorded", short(gitOut("rev-parse", "HEAD")))
}

type step struct {
	name string
	dir  string
	cmd  []string
}

func planFor(files []string, full bool) []step {
	var py, js, rust, native bool
	for _, f := range files {
		switch {
		case docsOnly(f):
			continue
		case strings.HasSuffix(f, ".py"):
			py = true
		}
		if (strings.HasPrefix(f, "desktop/ui/") || strings.HasPrefix(f, "extension/")) && strings.HasSuffix(f, ".js") {
			js, py = true, true // en.js is checked by pytest too
		}
		if strings.HasPrefix(f, "desktop/") && (strings.HasSuffix(f, ".rs") || strings.HasSuffix(f, ".toml") || strings.HasSuffix(f, "Cargo.lock")) {
			rust = true
		}
		if strings.HasPrefix(f, "desktop/gui/") || strings.HasPrefix(f, "desktop/app/") || strings.HasPrefix(f, "desktop/core/") ||
			strings.HasPrefix(f, "desktop/media/") || strings.HasPrefix(f, "desktop/ui/") || strings.HasPrefix(f, "bakin/catalog") ||
			f == "packaging/ui-smoke.mjs" || f == "packaging/ui-smoke.ps1" {
			native = true
		}
	}
	if full {
		py, js, rust, native = true, true, true, true
	}
	var plan []step
	if js {
		for _, f := range []string{"desktop/ui/i18n/en.js", "extension/background.js"} {
			plan = append(plan, step{"node --check " + f, ".", []string{"node", "--check", f}})
		}
		// bakin-core's English table is generated from en.js (PLAN-1.0 U11)
		plan = append(plan, step{"i18n table current (geni18n -check)", "tools/geni18n", []string{"go", "run", ".", "-check"}})
	}
	if py {
		plan = append(plan, step{"pytest", ".", []string{`.venv\Scripts\python.exe`, "-m", "pytest", "-q"}})
	}
	if rust {
		plan = append(plan, step{"cargo test --workspace", "desktop", []string{"cargo", "test", "-q", "--workspace"}})
		plan = append(plan, step{"cargo test bakin-ui --features probe", "desktop", []string{"cargo", "test", "-q", "-p", "bakin-ui", "--features", "probe"}})
	}
	if native {
		plan = append(plan, step{"native smoke", ".", []string{"pwsh", "-File", "packaging/ui-smoke.ps1", "-Native"}})
	}
	return plan
}

func docsOnly(f string) bool {
	return strings.HasPrefix(f, "docs/") || (strings.HasSuffix(f, ".md") && !strings.HasPrefix(f, "desktop/ui/"))
}

// Committed changes since base, plus what isn't committed yet.
func changed(base string) []string {
	seen := map[string]bool{}
	add := func(out string) {
		sc := bufio.NewScanner(strings.NewReader(out))
		for sc.Scan() {
			if f := strings.TrimSpace(sc.Text()); f != "" {
				seen[filepath.ToSlash(f)] = true
			}
		}
	}
	add(gitOut("diff", "--name-only", base+"...HEAD"))
	add(gitOut("diff", "--name-only", "HEAD"))
	add(gitOut("ls-files", "--others", "--exclude-standard"))
	out := make([]string, 0, len(seen))
	for f := range seen {
		out = append(out, f)
	}
	sort.Strings(out)
	return out
}

func record(root string) {
	gitDir := gitOut("rev-parse", "--git-dir")
	if !filepath.IsAbs(gitDir) {
		gitDir = filepath.Join(root, gitDir)
	}
	_ = os.WriteFile(filepath.Join(gitDir, "bakin-last-green"), []byte(gitOut("rev-parse", "HEAD")+"\n"), 0o644)
}

func run(dir, name string, args ...string) error {
	cmd := exec.Command(name, args...)
	cmd.Dir = dir
	cmd.Stdout, cmd.Stderr = os.Stdout, os.Stderr
	return cmd.Run()
}

func gitOut(args ...string) string {
	out, err := exec.Command("git", args...).Output()
	if err != nil {
		return ""
	}
	return strings.TrimSpace(string(out))
}

func short(ref string) string {
	if len(ref) > 10 && regexp.MustCompile(`^[0-9a-f]+$`).MatchString(ref) {
		return ref[:8]
	}
	return ref
}

func must(err error) {
	if err != nil {
		fail(err.Error())
	}
}

func fail(msg string) {
	fmt.Fprintln(os.Stderr, "bakincheck:", msg)
	os.Exit(2)
}

// ---------------------------------------------------------------- disk control

const lowDiskGB = 40

func diskReport(root string) {
	free := freeGB(filepath.VolumeName(root) + `\`)
	wt := dirGB(filepath.Join(root, ".claude", "worktrees"))
	tgt := dirGB(filepath.Join(root, "desktop", "target"))
	fmt.Printf("disk: %.0f GB free on %s · agent worktrees %.0f GB · build folder %.0f GB\n", free, filepath.VolumeName(root), wt, tgt)
	if free >= 0 && free < lowDiskGB {
		fmt.Printf("⚠ less than %d GB free: run with -clean (merged worktrees, incremental caches)\n", lowDiskGB)
	}
}

// Merged agent worktrees go (their branches stay), and the incremental caches cargo rebuilds.
func cleanUp(root string) {
	merged := map[string]bool{}
	for _, b := range strings.Split(gitOut("branch", "--merged", "dev", "--format=%(refname:short)"), "\n") {
		merged[strings.TrimSpace(b)] = true
	}
	for _, block := range strings.Split(gitOut("worktree", "list", "--porcelain"), "\n\n") {
		var path, branch string
		for _, line := range strings.Split(block, "\n") {
			if strings.HasPrefix(line, "worktree ") {
				path = strings.TrimPrefix(line, "worktree ")
			}
			if strings.HasPrefix(line, "branch refs/heads/") {
				branch = strings.TrimPrefix(line, "branch refs/heads/")
			}
		}
		if !strings.Contains(filepath.ToSlash(path), "/.claude/worktrees/") {
			continue
		}
		ahead := gitOut("log", "--oneline", "dev.."+branch)
		dirty := gitOut("-C", path, "status", "--porcelain")
		if !merged[branch] && ahead != "" || dirty != "" {
			fmt.Printf("keep %s (unmerged or uncommitted work)\n", filepath.Base(path))
			continue
		}
		if err := exec.Command("git", "worktree", "remove", "-f", "-f", path).Run(); err == nil {
			fmt.Printf("removed %s\n", filepath.Base(path))
		}
	}
	_ = exec.Command("git", "worktree", "prune").Run()
	for _, p := range []string{"debug/incremental", "release/incremental", "smoke/incremental"} {
		full := filepath.Join(root, "desktop", "target", filepath.FromSlash(p))
		if _, err := os.Stat(full); err == nil {
			_ = os.RemoveAll(full)
			fmt.Println("removed target/" + p)
		}
	}
}

func dirGB(dir string) float64 {
	var total int64
	_ = filepath.WalkDir(dir, func(_ string, d os.DirEntry, err error) error {
		if err == nil && !d.IsDir() {
			if info, e := d.Info(); e == nil {
				total += info.Size()
			}
		}
		return nil
	})
	return float64(total) / (1 << 30)
}
