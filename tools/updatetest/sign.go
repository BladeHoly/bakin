package main

// `updatetest sign`: release.ps1 -DryRun's signer (PLAN-1.0 β B2, QA C440). A key made for this
// run only, in memory: each package's `.sig` (what `tauri signer sign` writes: base64 of the
// minisign signature file, prehashed like Tauri's CLI) and the public half, so the dry run can
// check the feed with the updater's own code. Never Bakin's release key.
//
//	sign -file <package> -pub <file>            one package
//	sign -pub <file> <package> <package> …      several, with the same key (the zip and the
//	                                            installer, as one release signs both: β B3)

import (
	"flag"
	"fmt"
	"os"
	"path/filepath"
)

func signCmd(args []string) error {
	fs := flag.NewFlagSet("sign", flag.ExitOnError)
	file := fs.String("file", "", "the package to sign")
	pubOut := fs.String("pub", "", "write the run's public key (base64, tauri.conf.json's form) here")
	fs.Parse(args)
	files := fs.Args()
	if *file != "" {
		files = append([]string{*file}, files...)
	}
	if len(files) == 0 || *pubOut == "" {
		return fmt.Errorf("sign needs -pub and at least one package")
	}
	k, err := newKey()
	if err != nil {
		return err
	}
	for _, f := range files {
		data, err := os.ReadFile(f)
		if err != nil {
			return err
		}
		sig := k.sign(data, filepath.Base(f), "", true)
		if err := os.WriteFile(f+".sig", []byte(sig), 0o644); err != nil {
			return err
		}
		fmt.Println("signed", filepath.Base(f), "with a key made for this run:", k.idHex())
	}
	return os.WriteFile(*pubOut, []byte(k.pubB64()), 0o644)
}
