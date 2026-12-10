package main

import (
	"net"
	"net/http"
)

// feedURL: a local update feed with a newer version (9.9.9), for «Actualizar a…» (the `{{feed}}`
// of a state's Env, as BAKIN_UPDATE_URL, like the smoke's C398). The copy is only asked to look,
// never to update, and the package URL points nowhere.
var feedURL = func() string {
	l, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return ""
	}
	go http.Serve(l, http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"version":"9.9.9","notes":"Una prueba","platforms":{"windows-x86_64":{"url":"http://127.0.0.1:9/x.exe","signature":"x"}}}`))
	}))
	return "http://" + l.Addr().String() + "/latest.json"
}()
