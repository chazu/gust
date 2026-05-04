//! MOO value representation.
//!
//! ── Why this looks different from the Go version ─────────────────────────────
//!
//! In Go we wrote a struct with a `Type` tag and a bunch of fields, only one of
//! which is meaningful at a time:
//!
//!     type Value struct {
//!         Type ValueType
//!         Int  int64
//!         Str  string
//!         Flt  float64
//!         List []Value
//!     }
//!
//! That works, but it's a "wide" representation: every Value carries space for
//! every possible payload, and nothing prevents you from setting `Type=Str` and
//! then reading `.Int`. The compiler can't help you.
//!
//! Rust's `enum` is a real *tagged union* (a.k.a. sum type). Each variant
//! carries only the data it needs, and the compiler forces you to pattern-match
//! exhaustively when you read it — you cannot accidentally read the wrong
//! variant's payload, because you can only access fields *inside* a `match` arm
//! that has already proven which variant you have. This is one of the single
//! biggest day-to-day wins of Rust over Go.

use std::fmt;

/// A MOO value. Each variant owns its data — there are no references inside,
/// because we want `Value`s to live independently of the file buffer they were
/// parsed from. (The parser reads the file into temporary buffers and discards
/// them; if `Value::Str` held a `&str` pointing into one of those buffers, the
/// `Value` would dangle the moment the buffer was dropped.)
///
/// This is a recurring Rust pattern: at parse time, *eagerly copy* into owned
/// types so the resulting tree is self-contained and outlives the parser.
#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    Obj(i64),
    /// Owned `String`, not `&str`. See module comment for why.
    Str(String),
    Err(i32),
    /// `Vec<Value>` is owned, heap-allocated, and can be recursive because each
    /// element is behind an indirection (the heap allocation itself).
    /// Note that an enum variant *cannot* directly contain itself by value
    /// (`List(Vec<Value>)` is fine; `List(Value)` would be infinite-sized).
    List(Vec<Value>),
    /// MAP/HASH type (v5). Stored as a flat Vec where even indices are keys
    /// and odd indices are values: [k0, v0, k1, v1, ...].
    Map(Vec<Value>),
    Clear,
    None,
    Float(f64),
}

impl Value {
    /// On-disk type code (matches LambdaMOO v4/v5).
    #[allow(dead_code)]
    pub fn type_code(&self) -> i32 {
        match self {
            Value::Int(_) => 0,
            Value::Obj(_) => 1,
            Value::Str(_) => 2,
            Value::Err(_) => 3,
            Value::List(_) => 4,
            Value::Clear => 5,
            Value::None => 6,
            Value::Float(_) => 9,
            Value::Map(_) => 10,
        }
    }
}

/// `Display` is Rust's equivalent of Go's `fmt.Stringer` / `String() string`.
/// Implementing this trait makes `format!("{}", v)` / `println!("{}", v)` work.
///
/// The signature `fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result`
/// shows two lifetime concepts:
///   - `&self` — we borrow the value immutably for printing.
///   - `&mut Formatter<'_>` — the `'_` means "some lifetime, you (the
///     compiler) figure it out from context." We don't need to name it.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(n) => write!(f, "{}", n),
            Value::Obj(n) => write!(f, "#{}", n),
            // {:?} prints with Rust's debug formatting, which for &str gives us
            // proper escaping + quotes (like Go's %q).
            Value::Str(s) => write!(f, "{:?}", s),
            Value::Err(n) => write!(f, "{}", err_name(*n)),
            Value::Float(x) => write!(f, "{}", x),
            Value::List(xs) => {
                f.write_str("{")?;
                // Iterators with .enumerate() — idiomatic Rust for "give me
                // index and item." No manual counter variable needed.
                for (i, v) in xs.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    // The `?` operator: if `write!` returns Err, propagate it
                    // out of this fn. Equivalent to Go's
                    //   if err := ...; err != nil { return err }
                    // but as a single character.
                    write!(f, "{}", v)?;
                }
                f.write_str("}")
            }
            Value::Map(xs) => {
                f.write_str("[")?;
                // Display as key-value pairs: even indices are keys, odd are values.
                let mut first = true;
                let mut i = 0;
                while i + 1 < xs.len() {
                    if !first {
                        f.write_str(", ")?;
                    }
                    write!(f, "{} -> {}", xs[i], xs[i + 1])?;
                    first = false;
                    i += 2;
                }
                // Handle odd trailing element (shouldn't happen in valid data).
                if xs.len() % 2 == 1 {
                    if !first {
                        f.write_str(", ")?;
                    }
                    write!(f, "{} -> ???", xs[xs.len() - 1])?;
                }
                f.write_str("]")
            }
            Value::Clear => f.write_str("<clear>"),
            Value::None => f.write_str("<none>"),
        }
    }
}

fn err_name(n: i32) -> &'static str {
    // `&'static str` means "a string slice that lives for the entire program."
    // String literals are baked into the binary, so they always satisfy 'static.
    // This is why we can return references from this fn without lifetime
    // gymnastics — the data they point at outlives any caller.
    const NAMES: &[&str] = &[
        "E_NONE", "E_TYPE", "E_DIV", "E_PERM", "E_PROPNF", "E_VERBNF", "E_VARNF", "E_INVIND",
        "E_RECMOVE", "E_MAXREC", "E_RANGE", "E_ARGS", "E_NACC", "E_INVARG", "E_QUOTA", "E_FLOAT",
    ];
    // `usize` is the pointer-sized unsigned integer used for indexing.
    // We cast `i32 -> usize` only after bounds-checking, because casting a
    // negative i32 to usize would wrap to a huge positive number.
    if n >= 0 && (n as usize) < NAMES.len() {
        NAMES[n as usize]
    } else {
        "E_?"
    }
}
