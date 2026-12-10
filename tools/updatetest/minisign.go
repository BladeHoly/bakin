package main

// Minisign keys and signatures in the shape Tauri's updater reads (PLAN-1.0 β B7): the public key
// and each signature are the text of minisign's files, base64-encoded once more, which is what
// tauri.conf.json's `pubkey` and latest.json's `signature` hold. Test keys only: they are made in
// a temp folder for one run and never written to the repo (the fixtures keep only public parts).

import (
	"crypto/ed25519"
	"crypto/rand"
	"encoding/base64"
	"encoding/binary"
	"fmt"
	"strings"
	"time"

	"golang.org/x/crypto/blake2b"
)

type key struct {
	id   [8]byte
	priv ed25519.PrivateKey
	pub  ed25519.PublicKey
}

func newKey() (*key, error) {
	pub, priv, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		return nil, err
	}
	k := &key{priv: priv, pub: pub}
	if _, err := rand.Read(k.id[:]); err != nil {
		return nil, err
	}
	return k, nil
}

func (k *key) idHex() string {
	return fmt.Sprintf("%016X", binary.LittleEndian.Uint64(k.id[:]))
}

// pubB64 is tauri.conf.json's `pubkey`: base64 of the minisign public key file.
func (k *key) pubB64() string {
	raw := append([]byte("Ed"), k.id[:]...)
	raw = append(raw, k.pub...)
	file := "untrusted comment: minisign public key: " + k.idHex() + "\n" + base64.StdEncoding.EncodeToString(raw) + "\n"
	return base64.StdEncoding.EncodeToString([]byte(file))
}

// sign returns latest.json's `signature`: base64 of the .sig file. prehashed = "ED" (BLAKE2b-512
// of the data, what Tauri's CLI makes); otherwise legacy "Ed". version "" leaves it out of the
// trusted comment (old signatures had none).
func (k *key) sign(data []byte, file, version string, prehashed bool) string {
	alg, msg := "Ed", data
	if prehashed {
		h := blake2b.Sum512(data)
		alg, msg = "ED", h[:]
	}
	sig := ed25519.Sign(k.priv, msg)
	raw := append([]byte(alg), k.id[:]...)
	raw = append(raw, sig...)
	trusted := fmt.Sprintf("timestamp:%d\tfile:%s", time.Now().Unix(), file)
	if version != "" {
		trusted += "\tversion:" + version
	}
	global := ed25519.Sign(k.priv, append(append([]byte{}, sig...), []byte(trusted)...))
	var b strings.Builder
	b.WriteString("untrusted comment: signature from tauri secret key\n")
	b.WriteString(base64.StdEncoding.EncodeToString(raw) + "\n")
	b.WriteString("trusted comment: " + trusted + "\n")
	b.WriteString(base64.StdEncoding.EncodeToString(global) + "\n")
	return base64.StdEncoding.EncodeToString([]byte(b.String()))
}
