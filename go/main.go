package main

import (
	"fmt"
	"os"

	tea "github.com/charmbracelet/bubbletea"
)

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintf(os.Stderr, "usage: %s <db-file>\n", os.Args[0])
		os.Exit(2)
	}
	path := os.Args[1]

	db, err := Parse(path)
	if err != nil {
		// Header-only fallback for unsupported versions: still useful.
		v, herr := ParseHeader(path)
		if herr == nil {
			fmt.Fprintf(os.Stderr, "%s\n", err)
			fmt.Fprintf(os.Stderr, "detected format version %d (only v4/v5 fully supported)\n", v)
			os.Exit(1)
		}
		fmt.Fprintf(os.Stderr, "parse: %v\n", err)
		os.Exit(1)
	}

	p := tea.NewProgram(initialModel(db), tea.WithAltScreen())
	if _, err := p.Run(); err != nil {
		fmt.Fprintf(os.Stderr, "tui: %v\n", err)
		os.Exit(1)
	}
}
