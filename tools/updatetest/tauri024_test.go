package main

import "testing"

func TestSemverLikeThePlugin(t *testing.T) {
	for _, c := range []struct {
		a, b string
		less bool
	}{{"0.24.1", "1.0.0", true}, {"1.0.0", "1.0.0", false}, {"1.0.0-rc.1", "1.0.0", true}, {"1.0.0", "0.24.1", false}, {"0.9.4", "0.24.1", true}, {"v0.24.1", "1.0.0", true}} {
		if semverLess(c.a, c.b) != c.less {
			t.Errorf("%s < %s should be %v", c.a, c.b, c.less)
		}
	}
}

func TestNsisArgsLikeThePlugin(t *testing.T) {
	if got := installerParams([]string{"--background"}, "/TESTROOT=C:\\t"); got != `/P /UPDATE /R /ARGS --background /TESTROOT=C:\t` {
		t.Errorf("params: %s", got)
	}
	if got := installerParams(nil, ""); got != "/P /UPDATE /R /ARGS" {
		t.Errorf("no args: %s", got)
	}
	if got := escapeNsisArg("bakin://download?url=https://x/y"); got != `"bakin://download?url=https://x/y"` {
		t.Errorf("a slash is quoted: %s", got)
	}
	if got := escapeNsisArg(`a "b"`); got != `"a \"b\""` {
		t.Errorf("quotes: %s", got)
	}
}

func TestVerifyLikeThePlugin(t *testing.T) {
	k, _ := newKey()
	other, _ := newKey()
	data := []byte("MZ installer")
	if err := verifyLikeThePlugin(data, k.sign(data, "s.exe", "", true), k.pubB64(), "1.0.0"); err != nil {
		t.Fatal(err)
	}
	if err := verifyLikeThePlugin(data, k.sign(data, "s.exe", "", false), k.pubB64(), "1.0.0"); err != nil {
		t.Fatalf("legacy: %v", err)
	}
	if verifyLikeThePlugin([]byte("MZ other"), k.sign(data, "s.exe", "", true), k.pubB64(), "1.0.0") == nil {
		t.Error("another file passed")
	}
	if verifyLikeThePlugin(data, other.sign(data, "s.exe", "", true), k.pubB64(), "1.0.0") == nil {
		t.Error("another key passed")
	}
	if verifyLikeThePlugin(data, k.sign(data, "s.exe", "0.9.0", true), k.pubB64(), "1.0.0") == nil {
		t.Error("a signature for another version passed")
	}
	if err := verifyLikeThePlugin(data, k.sign(data, "s.exe", "1.0.0", true), k.pubB64(), "1.0.0"); err != nil {
		t.Errorf("its own version: %v", err)
	}
}
