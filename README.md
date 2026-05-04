# gust — a MOO database inspector, in Go and Rust

A small TUI for inspecting [LambdaMOO](https://www.hayseed.net/MOO/) database
dumps. Implemented twice: first in Go with [Bubble Tea](https://github.com/charmbracelet/bubbletea),
then ported to Rust with [ratatui](https://github.com/ratatui/ratatui). The
Rust port is heavily commented to explain borrow-checker behavior and
idiomatic Rust patterns to readers coming from Go.

Supports LambdaMOO format **v4** and HellMOO/LambdaMOO **v5** (adds MAP/HASH type).
ToastStunt **v17** dumps are detected; full v17 parsing is future work.

## Layout

```
gust/
├── go/                          # Bubble Tea TUI
│   ├── main.go
│   ├── parser.go                # v4 parser
│   ├── tui.go                   # three-pane layout
│   ├── types.go
│   ├── value.go
│   └── parser_test.go
├── rust/                        # ratatui port (heavily commented)
│   └── src/
│       ├── main.rs
│       ├── parser.rs
│       ├── tui.rs
│       ├── types.rs
│       └── value.rs
├── LambdaCore-12Apr99.db        # sample v4 database
├── hellcore.db                  # sample v5 database (HellMOO)
└── toastcore.db                 # sample v17 database (ToastStunt)
```

## Running

```
# Go
cd go && go run . ../LambdaCore-12Apr99.db

# Rust
cd rust && cargo run --release -- ../LambdaCore-12Apr99.db
```

Keys: `tab`/`shift-tab` cycle panes · `j`/`k` move · `g`/`G` top/bottom ·
`v`/`p` switch verbs/properties · `q` quit.

## License

The Go and Rust source code in this repo is MIT-licensed. The bundled
database dumps are third-party content distributed under their original
terms (LambdaCore: public domain; toastcore: see
[lisdude/toastcore](https://github.com/lisdude/toastcore)).
