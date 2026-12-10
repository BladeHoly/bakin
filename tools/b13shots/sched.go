package main

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"
	"unsafe"
)

// The scheduler: the jobs in area order (a's first, so its reviewer can start while the rest is
// still being captured), at most -par app copies at once (5 by default), backing off to 3 when
// free memory drops under 6 GB or a run timed out. The web build is one single-instance
// identifier: one web copy at a time, taken only when it's free (a slot never waits on it).
// When every job of an area is done, its pictures are linked, <area>\index.json and <area>\DONE
// are written and a line «AREA-DONE <area> <pairs>» is printed.

var timedOut atomic.Bool

type memStatus struct {
	Length, MemoryLoad                        uint32
	TotalPhys, AvailPhys, TotalPageFile       uint64
	AvailPageFile, TotalVirtual, AvailVirtual uint64
	AvailExtendedVirtual                      uint64
}

func freeRAMGB() float64 {
	k := syscall.NewLazyDLL("kernel32.dll").NewProc("GlobalMemoryStatusEx")
	m := memStatus{Length: uint32(unsafe.Sizeof(memStatus{}))}
	if r, _, _ := k.Call(uintptr(unsafe.Pointer(&m))); r == 0 {
		return -1
	}
	return float64(m.AvailPhys) / (1 << 30)
}

func limitNow(max int) int {
	if max > 3 && (timedOut.Load() || (func() bool { f := freeRAMGB(); return f >= 0 && f < 6 })()) {
		return 3
	}
	return max
}

func noteTimeout(err error) {
	if err == nil {
		return
	}
	s := err.Error()
	if strings.Contains(s, "no respondió") || strings.Contains(s, "en 30 s") || strings.Contains(s, "no quedó lista") || strings.Contains(s, "Timeout") {
		if !timedOut.Swap(true) {
			fmt.Println("note: a run timed out: at most 3 copies from now on")
		}
	}
}

func schedule(jobs []*job, max int, run func(*job, int), areaDone func(string)) {
	left := map[string]int{}
	for _, j := range jobs {
		left[j.area]++
	}
	var mu sync.Mutex
	cond := sync.NewCond(&mu)
	running, webBusy := 0, false
	pending := append([]*job{}, jobs...)
	var wg sync.WaitGroup
	n := 0
	mu.Lock()
	for len(pending) > 0 {
		idx := -1
		if running < limitNow(max) {
			for i, j := range pending {
				if !j.web || !webBusy {
					idx = i
					break
				}
			}
		}
		if idx < 0 {
			// woken by a job that ends; a timer too, so a memory back-off is seen
			go func() { time.Sleep(2 * time.Second); cond.Broadcast() }()
			cond.Wait()
			continue
		}
		j := pending[idx]
		pending = append(pending[:idx], pending[idx+1:]...)
		running++
		if j.web {
			webBusy = true
		}
		n++
		wg.Add(1)
		go func(j *job, n int) {
			defer wg.Done()
			run(j, n)
			mu.Lock()
			running--
			if j.web {
				webBusy = false
			}
			left[j.area]--
			done := left[j.area] == 0
			mu.Unlock()
			if done {
				areaDone(j.area)
			}
			cond.Broadcast()
		}(j, n)
		mu.Unlock()
		time.Sleep(300 * time.Millisecond)
		mu.Lock()
	}
	mu.Unlock()
	wg.Wait()
}

// finishArea: the web pictures under every preset's name, the area's index and its DONE mark.
func finishArea(out, area string, presets []string) {
	linkPresets(out, presets, area)
	// a partial run (-skip-native, -only…) keeps the earlier runs' pictures of this area
	mergeShots(out)
	list := buildPairs(out, area)
	writePairs(filepath.Join(out, areaNames[area], "index.json"), list)
	both := 0
	for _, p := range list {
		if p.Diff != nil {
			both++
		}
	}
	_ = os.WriteFile(filepath.Join(out, areaNames[area], "DONE"), []byte(fmt.Sprintf("%d pairs, %s\n", both, time.Now().Format(time.RFC3339))), 0o644)
	fmt.Printf("AREA-DONE %s %d\n", areaNames[area], both)
}
