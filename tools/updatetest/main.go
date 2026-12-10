// updatetest: Bakin's update test (PLAN-1.0 β B7, QA C366) and its fixtures. Nothing here goes
// online: the feed and the packages come from a fixture server on 127.0.0.1, signed with a key
// made for this run in a temp folder (never Bakin's release key, never written to the repo).
//
//	go -C tools/updatetest run . fixtures -out ../../tests/fixtures/core/update
//	    the public parts the Rust tests read (a key's public half, a package, its signatures)
//	go -C tools/updatetest run . e2e -old <bakin.exe> -new <bakin.exe> [-work <dir>]
//	    an old native build updates to a newer one, both as test copies in temp folders:
//	    a tampered package is refused, a package that doesn't start is rolled back, a good one
//	    is swapped in and the new version opens (both builds need `--features probe`)
//	go -C tools/updatetest run . sign -file <package> -pub <file>
//	    release.ps1 -DryRun: signs a package with a key made for this run (writes <package>.sig
//	    and the run's public key); never Bakin's release key
//	go -C tools/updatetest run . tauri024 -setup <setup.exe> -work <dir> [-run -extra <args>] (or -feed/-pub/-dir)
//	    a 0.24 (Tauri) updating to the 1.0 installer as tauri-plugin-updater 2.14 does (tauri024.go)
//	go -C tools/updatetest run . serve -root <dir> -portfile <file>
//	    only the fixture server (for trying by hand)
package main

import (
	"fmt"
	"os"
)

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintln(os.Stderr, "usage: updatetest fixtures|e2e|serve [flags]")
		os.Exit(2)
	}
	var err error
	switch os.Args[1] {
	case "fixtures":
		err = fixtures(os.Args[2:])
	case "e2e":
		err = e2e(os.Args[2:])
	case "serve":
		err = serveCmd(os.Args[2:])
	case "sign":
		err = signCmd(os.Args[2:])
	case "tauri024":
		err = tauri024(os.Args[2:])
	default:
		err = fmt.Errorf("unknown command %q", os.Args[1])
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, "updatetest:", err)
		os.Exit(1)
	}
}
