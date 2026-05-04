//! moo-inspect — a TUI for inspecting LambdaMOO v4/v5 database dumps.
//!
//! This Rust port of the Go original is heavily commented to highlight
//! borrow-checker behavior, ownership patterns, and Rust idioms. Read the
//! modules in roughly this order: `value` → `types` → `parser` → `tui`.

// `mod` declarations bring sibling files into the module tree. Without these,
// the files exist on disk but the compiler doesn't see them.
mod parser;
mod tui;
mod types;
mod value;

use std::process::ExitCode;

fn main() -> ExitCode {
    // `env::args()` returns an iterator. We collect into Vec<String> so we
    // can index. The type annotation is needed because `.collect()` is
    // generic — the compiler won't always infer the target collection.
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "usage: {} <db-file>",
            args.first().map(String::as_str).unwrap_or("moo-inspect")
        );
        return ExitCode::from(2);
    }
    let path = &args[1];

    // The classic Result-handling shape: `match` on the variants and decide
    // what to do per case. For more complex flow you'd reach for `?` and a
    // helper fn returning `Result`, but here we want different exit codes.
    match parser::parse(path) {
        Ok(db) => {
            // `if let Err(e) = expr` matches just one variant. Cleaner than a
            // full `match` when you only care about one case.
            if let Err(e) = tui::run(&db) {
                eprintln!("tui: {}", e);
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(parser::ParseError::UnsupportedVersion(v)) => {
            eprintln!("unsupported MOO db version {} (only v4/v5 supported)", v);
            ExitCode::from(1)
        }
        Err(parser::ParseError::Io(e)) => {
            eprintln!("parse error: {}", e);
            if let Ok(v) = parser::parse_header(path) {
                eprintln!("(detected format version {})", v);
            }
            ExitCode::from(1)
        }
    }
}
