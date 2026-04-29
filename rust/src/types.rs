// Many fields are part of the data model exposed for inspection; the TUI
// doesn't read every one of them, but they are correct & useful API surface.
#![allow(dead_code)]

//! The MOO database object model.
//!
//! ── Ownership model ──────────────────────────────────────────────────────────
//!
//! The whole tree is owned: `Database` owns `Vec<Object>`, each `Object` owns
//! its `Vec<VerbDef>` etc., and `VerbDef::code` owns its `Vec<String>`. There
//! are no references between these structs, which means the entire database
//! can be moved around (e.g., handed from the parser to the TUI) without any
//! lifetime annotations on the types themselves.
//!
//! Compare with the alternative: if `Object::name` were a `&str` borrowing
//! from the file buffer, `Object` would need a lifetime parameter
//! `Object<'a>`, and that lifetime would propagate into `Database<'a>`, into
//! the TUI struct, into every function signature… A whole lifetime soup, just
//! to save some allocations on a one-shot read of a 250KB file. Owned types
//! here are the right call. Rule of thumb: borrow when it's cheap and the
//! source clearly outlives the borrow; own when in doubt.

use crate::value::Value;

/// Verb metadata stored on the object. The verb's program text is stored
/// separately in the dump (it appears in a second pass after all objects), and
/// we attach it to `code` once parsed.
#[derive(Debug, Clone)]
pub struct VerbDef {
    pub names: String,
    pub owner: i64,
    pub perms: i32,
    pub prep: i32,
    pub code: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PropDef {
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct PropVal {
    pub value: Value,
    pub owner: i64,
    pub perms: i32,
}

/// One MOO object. Recycled slots get `recycled: true` and otherwise empty
/// fields — we keep them so that `db.objects[id]` lookups are O(1).
///
/// `#[derive(Default)]` auto-generates a `Default::default()` that gives you a
/// zero-ish instance. This is convenient for placeholder slots in the
/// recycled-objects case. Each field type must itself be `Default` for derive
/// to work — `String`, `i64`, `Vec<T>` all are.
#[derive(Debug, Clone, Default)]
pub struct Object {
    pub id: i64,
    pub recycled: bool,

    pub name: String,
    pub flags: i32,
    pub owner: i64,
    pub location: i64,
    pub contents: i64,
    pub next: i64,
    pub parent: i64,
    pub child: i64,
    pub sibling: i64,

    pub verbs: Vec<VerbDef>,
    pub propdefs: Vec<PropDef>,
    pub propvals: Vec<PropVal>,
}

#[derive(Debug, Default)]
pub struct Database {
    pub version: i32,
    pub total_objects: usize,
    pub total_verbs: usize,
    pub total_players: usize,
    pub players: Vec<i64>,
    /// Index = object id. Recycled slots are marked via `Object::recycled`.
    pub objects: Vec<Object>,
}
