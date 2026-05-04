//! LambdaMOO v4 database parser.
//!
//! ── The `Scanner` and the "can't return a reference to self's buffer" lesson ─
//!
//! The most natural-looking design — a `next_line(&mut self) -> &str` that
//! reads into an internal buffer and hands you back a slice — is the *first*
//! thing the borrow checker will reject, and understanding why is one of the
//! foundational Rust insights.
//!
//! The conflict: such a function would have signature
//!
//!     fn next_line<'a>(&'a mut self) -> &'a str
//!
//! meaning "the returned `&str` borrows from `self` for as long as you hold
//! it." That borrow is *exclusive* (because `&mut self`). So while you're
//! holding the string, you can't call `next_line` again — but of course a
//! parser needs to call it repeatedly, *while still holding* references to
//! previously-read lines (e.g., the object's name while you're parsing its
//! verbs). The compiler is correctly preventing aliasing of a buffer that
//! `next_line` would overwrite on each call.
//!
//! The solution we use: `next_line` returns an *owned* `String`, copied out of
//! the buffer. This costs an allocation per line (cheap — the file is 250KB),
//! decouples the returned data from the scanner's buffer, and is what every
//! production line-oriented parser does in Rust.

use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

use crate::types::{Database, Object, PropDef, PropVal, VerbDef};
use crate::value::Value;

/// A simple line scanner. Wraps `BufReader<File>`.
///
/// Why not `&mut dyn BufRead` instead of generic `<R: BufRead>`?
/// Generics monomorphize — the compiler stamps out a specialized version for
/// each concrete type, no virtual dispatch. For a hot loop reading every line
/// of a database, that matters. `dyn BufRead` would be fine functionally but
/// adds a vtable indirection per call.
pub struct Scanner<R: BufRead> {
    /// `pub(crate)` would expose this within the crate; we keep it private.
    reader: R,
    pub line: usize,
}

impl<R: BufRead> Scanner<R> {
    pub fn new(reader: R) -> Self {
        Self { reader, line: 0 }
    }

    /// Read one line, stripping the trailing `\n`/`\r\n`.
    ///
    /// `Result<String, io::Error>` is a sum type — either the success value or
    /// an error. The `?` operator propagates errors; if we wrote `.unwrap()`
    /// instead, parse errors would crash the program. The `?` operator only
    /// works when the function's return type can be constructed from the
    /// inner error type via `From` — `io::Error -> io::Error` is trivially
    /// true here.
    pub fn next_line(&mut self) -> io::Result<String> {
        let mut buf = String::new();
        // `read_line` *appends* to `buf` (one of those API quirks worth
        // remembering). We pass `&mut buf` to give read_line write access.
        let n = self.reader.read_line(&mut buf)?;
        if n == 0 {
            // EOF before any byte — convert to an error so callers can use `?`.
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "EOF"));
        }
        self.line += 1;
        // Trim trailing line endings without allocating again.
        // `truncate` shrinks the String in place.
        while buf.ends_with('\n') || buf.ends_with('\r') {
            buf.truncate(buf.len() - 1);
        }
        Ok(buf)
    }

    pub fn next_int(&mut self) -> io::Result<i64> {
        let l = self.next_line()?;
        // `.trim()` returns `&str` borrowed from `l`. That borrow is fine: `l`
        // lives until the end of this function, longer than the borrow itself.
        l.trim()
            .parse::<i64>()
            // `map_err` transforms the Err variant of a Result without
            // touching Ok. Closure syntax `|e| { ... }` is Rust's `func(e) {...}`.
            .map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("line {}: expected int, got {:?}: {}", self.line, l, e),
                )
            })
    }

    pub fn next_float(&mut self) -> io::Result<f64> {
        let l = self.next_line()?;
        l.trim().parse::<f64>().map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("line {}: expected float: {}", self.line, e),
            )
        })
    }
}

/// Parse just the version banner. Used as a fallback when the full parse
/// fails, to give a useful error for v17 dumps.
///
/// `impl AsRef<Path>` — generic argument that accepts anything convertible to
/// `&Path`: `&str`, `String`, `PathBuf`, etc. This is the idiomatic way to
/// take "a path-ish thing" without forcing callers to convert.
pub fn parse_header<P: AsRef<Path>>(path: P) -> io::Result<i32> {
    let f = File::open(path)?;
    let mut s = Scanner::new(BufReader::new(f));
    let first = s.next_line()?;
    extract_version(&first).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("not a MOO database: {:?}", first),
        )
    })
}

fn extract_version(line: &str) -> Option<i32> {
    // No regex crate dependency — the format is stable. Find the marker and
    // parse the number after it.
    let marker = "Format Version ";
    let start = line.find(marker)? + marker.len();
    // `line[start..]` is a string slice — borrowing into `line`, no copy.
    let rest = &line[start..];
    // take_while gives an iterator of chars while predicate holds; then we
    // collect them into a String to parse. `::<String>` is the "turbofish":
    // it tells `.collect()` what to collect into.
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// Parse a full v4 database. Returns `Result<Database, ParseError>` where
/// `ParseError` carries the version we managed to detect, if any, so the
/// caller can show a useful diagnostic for unsupported versions.
#[derive(Debug)]
pub enum ParseError {
    /// We read the version banner but the version is not v4.
    UnsupportedVersion(i32),
    /// Something went wrong with I/O or with the format itself.
    Io(io::Error),
}

// Implementing `From<io::Error> for ParseError` lets us use `?` on
// `io::Result` values inside functions that return `Result<_, ParseError>`.
// The `?` operator calls `.into()` on the error to convert, which uses `From`.
impl From<io::Error> for ParseError {
    fn from(e: io::Error) -> Self {
        ParseError::Io(e)
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::UnsupportedVersion(v) => write!(f, "unsupported MOO db version {}", v),
            ParseError::Io(e) => write!(f, "{}", e),
        }
    }
}

impl std::error::Error for ParseError {}

pub fn parse<P: AsRef<Path>>(path: P) -> Result<Database, ParseError> {
    let f = File::open(path)?;
    let mut s = Scanner::new(BufReader::new(f));

    let first = s.next_line()?;
    let version = extract_version(&first).ok_or_else(|| {
        ParseError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("not a MOO database: {:?}", first),
        ))
    })?;
    if version != 4 && version != 5 {
        return Err(ParseError::UnsupportedVersion(version));
    }

    // `as usize` casts an i64 to usize. Safe here because we just parsed
    // these and the file's small; in defensive code you'd use `try_into()`.
    let total_objects = s.next_int()? as usize;
    let total_verbs = s.next_int()? as usize;
    let _dummy = s.next_int()?;
    let total_players = s.next_int()? as usize;

    // `Vec::with_capacity(n)` pre-allocates. Saves repeated reallocations as
    // we push. (`Vec::new()` works too, just slower.)
    let mut players = Vec::with_capacity(total_players);
    for _ in 0..total_players {
        // `_` as a binding name = "I don't care about this value." Using `_`
        // for a *type* (`let x: _ = ...`) means "infer it." Different uses,
        // same character.
        players.push(s.next_int()?);
    }

    // Pre-fill with default Object so we can place each parsed object at its
    // correct index regardless of file order. The vec owns all of these now.
    let mut objects: Vec<Object> = (0..total_objects).map(|_| Object::default()).collect();

    for i in 0..total_objects {
        let obj = read_object(&mut s).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("object {}: {}", i, e),
            )
        })?;
        if obj.recycled {
            // Mark slot, preserve id.
            objects[i] = Object {
                id: i as i64,
                recycled: true,
                ..Object::default()
            };
        } else {
            let id = obj.id as usize;
            if id < objects.len() {
                // Move `obj` into the slot. After this line, `obj` is no
                // longer accessible — Rust's move semantics. (In Go, `obj`
                // would still be a valid copy; here, ownership has transferred.)
                objects[id] = obj;
            }
        }
    }

    // Verb programs section.
    for i in 0..total_verbs {
        let header = s.next_line()?;
        let header = header.trim().trim_start_matches('#');
        // `split_once` is the cleanest "split on first occurrence" — returns
        // `Option<(&str, &str)>`. The `ok_or_else` converts None into an
        // error so we can `?` it.
        let (oid_s, idx_s) = header.split_once(':').ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("verb program {} bad header: {:?}", i, header),
            )
        })?;
        let oid: i64 = oid_s.parse().map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData, "bad verb program oid")
        })?;
        let idx: usize = idx_s.parse().map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData, "bad verb program idx")
        })?;

        let mut code = Vec::new();
        loop {
            let l = s.next_line()?;
            if l == "." {
                break;
            }
            code.push(l);
        }

        // ── A classic borrow-checker scenario ────────────────────────────────
        // We want to mutate `objects[oid].verbs[idx].code = code;`. That works
        // directly here because we have unique mutable access to `objects`
        // (no aliasing reference is alive). If we'd taken `let o = &objects[oid]`
        // earlier in this loop body, that immutable borrow would still be
        // alive and we couldn't take a mutable one. Each loop iteration is
        // its own scope, so any borrow taken inside ends at the closing brace.
        if oid >= 0 && (oid as usize) < objects.len() {
            let oid = oid as usize;
            if idx < objects[oid].verbs.len() {
                objects[oid].verbs[idx].code = code;
            }
        }
    }

    Ok(Database {
        version,
        total_objects,
        total_verbs,
        total_players,
        players,
        objects,
    })
}

fn read_object<R: BufRead>(s: &mut Scanner<R>) -> io::Result<Object> {
    let header = s.next_line()?;
    let header = header.trim();
    if !header.starts_with('#') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("expected object header, got {:?}", header),
        ));
    }
    if header.contains("recycled") {
        // Note: `header.split_whitespace().next()` returns Option<&str>. We
        // unwrap with .unwrap_or(...) for simplicity since we already know
        // header starts with '#'.
        let id_s = header
            .split_whitespace()
            .next()
            .unwrap_or("#-1")
            .trim_start_matches('#');
        let id: i64 = id_s.parse().unwrap_or(-1);
        return Ok(Object {
            id,
            recycled: true,
            ..Object::default()
        });
    }
    let id: i64 = header.trim_start_matches('#').parse().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad object header: {:?}", header),
        )
    })?;

    let name = s.next_line()?;
    let _old_handles = s.next_line()?; // historically used, always empty now

    let flags = s.next_int()? as i32;
    let owner = s.next_int()?;
    let location = s.next_int()?;
    let contents = s.next_int()?;
    let next = s.next_int()?;
    let parent = s.next_int()?;
    let child = s.next_int()?;
    let sibling = s.next_int()?;

    let nv = s.next_int()? as usize;
    // Build the Vec via iterator + collect. `Result<Vec<_>, _>` collected
    // from an iterator of `Result`s short-circuits on the first error —
    // very idiomatic Rust.
    let verbs: Vec<VerbDef> = (0..nv)
        .map(|_| -> io::Result<VerbDef> {
            Ok(VerbDef {
                names: s.next_line()?,
                owner: s.next_int()?,
                perms: s.next_int()? as i32,
                prep: s.next_int()? as i32,
                code: Vec::new(),
            })
        })
        .collect::<io::Result<Vec<_>>>()?;

    let npd = s.next_int()? as usize;
    let propdefs: Vec<PropDef> = (0..npd)
        .map(|_| -> io::Result<PropDef> {
            Ok(PropDef {
                name: s.next_line()?,
            })
        })
        .collect::<io::Result<Vec<_>>>()?;

    let npv = s.next_int()? as usize;
    let propvals: Vec<PropVal> = (0..npv)
        .map(|_| -> io::Result<PropVal> {
            Ok(PropVal {
                value: read_value(s)?,
                owner: s.next_int()?,
                perms: s.next_int()? as i32,
            })
        })
        .collect::<io::Result<Vec<_>>>()?;

    Ok(Object {
        id,
        recycled: false,
        name,
        flags,
        owner,
        location,
        contents,
        next,
        parent,
        child,
        sibling,
        verbs,
        propdefs,
        propvals,
    })
}

fn read_value<R: BufRead>(s: &mut Scanner<R>) -> io::Result<Value> {
    let t = s.next_int()?;
    // `match` on i64 is exhaustive but we don't need to enumerate every i64 —
    // the `_` arm catches the rest. Compare with Go's switch's default.
    Ok(match t {
        0 => Value::Int(s.next_int()?),
        1 => Value::Obj(s.next_int()?),
        2 => Value::Str(s.next_line()?),
        3 => Value::Err(s.next_int()? as i32),
        4 => {
            let n = s.next_int()? as usize;
            // Recursion! `read_value` calls itself via `read_value(s)`.
            // No stack-overflow risk for sane MOO dumps; for adversarial
            // inputs you'd add a depth limit.
            let mut xs = Vec::with_capacity(n);
            for _ in 0..n {
                xs.push(read_value(s)?);
            }
            Value::List(xs)
        }
        10 => {
            // MAP/HASH type (v5). On-disk format is identical to LIST:
            // a count N followed by N values. Keys and values alternate
            // as flat elements: [k0, v0, k1, v1, ...].
            let n = s.next_int()? as usize;
            let mut xs = Vec::with_capacity(n);
            for _ in 0..n {
                xs.push(read_value(s)?);
            }
            Value::Map(xs)
        }
        5 => Value::Clear,
        6 => Value::None,
        9 => Value::Float(s.next_float()?),
        other => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unknown value type {} at line {}", other, s.line),
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lambdacore() {
        let db = parse("../LambdaCore-12Apr99.db").expect("parse");
        assert_eq!(db.version, 4);
        assert!(db.total_objects > 0, "no objects parsed");
        assert_eq!(db.objects[0].name, "The System Object");
        let with_code: usize = db
            .objects
            .iter()
            .flat_map(|o| o.verbs.iter())
            .filter(|v| !v.code.is_empty())
            .count();
        eprintln!(
            "v={} objs={} verbs={} with_code={}",
            db.version, db.total_objects, db.total_verbs, with_code
        );
        assert!(with_code > 1500, "expected most verbs to have code");
    }

    #[test]
    fn parses_hellcore() {
        let db = parse("../hellcore.db").expect("parse");
        assert_eq!(db.version, 5);
        assert_eq!(db.total_objects, 373);
        assert_eq!(db.total_verbs, 4380);
        assert_eq!(db.objects[0].name, "The System Object");
        let with_code: usize = db
            .objects
            .iter()
            .flat_map(|o| o.verbs.iter())
            .filter(|v| !v.code.is_empty())
            .count();
        eprintln!(
            "v={} objs={} verbs={} with_code={}",
            db.version, db.total_objects, db.total_verbs, with_code
        );
        assert!(with_code > 0, "no verb code attached");
    }
}
