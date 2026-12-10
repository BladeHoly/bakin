package main

import (
	"errors"
	"flag"
	"fmt"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
)

func errf(format string, a ...any) error { return errors.New(fmt.Sprintf(format, a...)) }

// server answers from a folder on 127.0.0.1 only and remembers every path asked (the test checks
// nothing else was requested and that the real feed never was).
type server struct {
	root string
	mu   sync.Mutex
	seen []string
	ln   net.Listener
}

func startServer(root string) (*server, error) {
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return nil, err
	}
	s := &server{root: root, ln: ln}
	go http.Serve(ln, s)
	return s, nil
}

func (s *server) url(name string) string {
	return fmt.Sprintf("http://127.0.0.1:%d/%s", s.ln.Addr().(*net.TCPAddr).Port, name)
}

func (s *server) requests() []string {
	s.mu.Lock()
	defer s.mu.Unlock()
	return append([]string(nil), s.seen...)
}

func (s *server) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	s.mu.Lock()
	s.seen = append(s.seen, r.URL.Path)
	s.mu.Unlock()
	name := strings.TrimPrefix(r.URL.Path, "/")
	if name == "" || strings.Contains(name, "..") || strings.ContainsAny(name, `\:`) {
		http.NotFound(w, r)
		return
	}
	data, err := os.ReadFile(filepath.Join(s.root, name))
	if err != nil {
		http.NotFound(w, r)
		return
	}
	// "cut-<name>": announce the whole size, send half, hang up (a download cut midway)
	w.Header().Set("Content-Length", fmt.Sprint(len(data)))
	if strings.HasPrefix(name, "cut-") {
		w.Write(data[:len(data)/2])
		if hj, ok := w.(http.Hijacker); ok {
			if c, _, err := hj.Hijack(); err == nil {
				c.Close()
			}
		}
		return
	}
	w.Write(data)
}

func serveCmd(args []string) error {
	fs := flag.NewFlagSet("serve", flag.ExitOnError)
	root := fs.String("root", ".", "folder to serve")
	portfile := fs.String("portfile", "", "write the port here")
	fs.Parse(args)
	s, err := startServer(*root)
	if err != nil {
		return err
	}
	if *portfile != "" {
		os.WriteFile(*portfile, []byte(fmt.Sprint(s.ln.Addr().(*net.TCPAddr).Port)), 0o644)
	}
	fmt.Println("serving", *root, "at", s.url(""))
	select {}
}
