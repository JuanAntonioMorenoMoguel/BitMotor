//! JSON data files with useful errors, and saves of whole structs.
//!
//! Content written by hand (relative paths are looked for with files::asset_path):
//!     let mut heroes = data::open("data/heroes.json");
//!     for id in heroes.keys() {
//!         let mut hero = heroes.child(&id);
//!         let health: f32 = hero.get("Health", 10.0);
//!         let name: String = hero.get("Name", id.clone());
//!     }   // fields nobody read are reported as unknown (typos), with file and line
//!     if !heroes.ok() { ... }   // something had the wrong type: already in the log
//!
//! Saves (relative paths go to files::save_path), with serde:
//!     #[derive(Serialize, Deserialize, Default)] #[serde(default)]
//!     struct Progress { level: i32, coins: i32 }
//!     data::save("progress.json", &progress);
//!     let progress: Progress = data::load("progress.json").unwrap_or_default();
//! With #[serde(default)], fields missing in the file keep their default value, so adding fields never
//! breaks old saves. Broken or hostile files never panic: they give None (or fallbacks) and a log error.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

struct DocumentFile {
    name: String,
    text: String,
    ok: Cell<bool>,
}

/// A JSON value being read: a whole file or a part of it.
pub struct Document {
    file: Rc<DocumentFile>,
    node: Option<Rc<Value>>,
    path: String,
    key: String,
    parent_key: String,
    used: RefCell<Vec<String>>,
    read_by_field: Cell<bool>,
}

fn line_of(text: &str, key: &str, context: &str) -> usize {
    if key.is_empty() {
        return 0;
    }
    let quoted = |k: &str| format!("\"{k}\"");
    let start = if context.is_empty() { 0 } else { text.find(&quoted(context)).unwrap_or(0) };
    let at = text[start..].find(&quoted(key)).map(|a| a + start).or_else(|| text.find(&quoted(key)));
    match at {
        Some(at) => 1 + text[..at].matches('\n').count(),
        None => 0,
    }
}

/// What a JSON value is, in words, for messages.
impl Document {
    fn missing(name: &str) -> Document {
        let file = Rc::new(DocumentFile { name: name.to_string(), text: String::new(), ok: Cell::new(false) });
        Document::new(file, None, String::new(), String::new(), String::new())
    }

    fn new(file: Rc<DocumentFile>, node: Option<Rc<Value>>, path: String, key: String, parent_key: String) -> Self {
        Document { file, node, path, key, parent_key, used: RefCell::new(Vec::new()), read_by_field: Cell::new(false) }
    }

    /// The file was read and everything read so far had the right type.
    pub fn ok(&self) -> bool {
        self.file.ok.get()
    }
    /// File name, for messages.
    pub fn name(&self) -> &str {
        &self.file.name
    }
    /// The JSON value itself (None when missing).
    pub fn value(&self) -> Option<&Value> {
        self.node.as_deref()
    }
    pub fn has(&self, key: &str) -> bool {
        matches!(self.node.as_deref(), Some(Value::Object(o)) if o.contains_key(key))
    }

    fn mark_used(&self, key: &str) {
        let mut used = self.used.borrow_mut();
        if !used.iter().any(|k| k == key) {
            used.push(key.to_string());
        }
    }

    fn member(&self, key: &str) -> Document {
        self.mark_used(key);
        self.read_by_field.set(true);
        let node = match self.node.as_deref() {
            Some(Value::Object(o)) => o.get(key).cloned().map(Rc::new),
            _ => None,
        };
        let path = if self.path.is_empty() { key.to_string() } else { format!("{}.{key}", self.path) };
        Document::new(self.file.clone(), node, path, key.to_string(), self.key.clone())
    }

    /// The field's value, or `fallback` if it is missing. A value of the wrong type logs an error (file,
    /// line and field), marks the document as not ok and gives `fallback`.
    pub fn get<T: DeserializeOwned>(&mut self, key: &str, fallback: T) -> T {
        let member = self.member(key);
        let Some(node) = member.node.as_deref() else { return fallback };
        match T::deserialize(node) {
            Ok(v) => v,
            Err(e) => {
                member.mismatch(&friendly_expected(&e.to_string()));
                fallback
            }
        }
    }

    /// Reads the whole document as T (serde). None, with the error logged, if it does not fit.
    pub fn read<T: DeserializeOwned>(&self) -> Option<T> {
        let node = self.node.as_deref()?;
        match T::deserialize(node) {
            Ok(v) => Some(v),
            Err(e) => {
                self.report(true, "", &format!("{}: {e}", if self.path.is_empty() { "the root" } else { &self.path }));
                None
            }
        }
    }

    /// A sub-object to read field by field. Missing: an empty Document (has is false, get gives fallbacks).
    pub fn child(&mut self, key: &str) -> Document {
        let child = self.member(key);
        if let Some(node) = child.node.as_deref() {
            if !node.is_object() {
                child.mismatch("an object {...}");
            }
        }
        child
    }

    /// The elements of an array field, to read one by one. Missing: none. Not an array: an error, and none.
    pub fn list(&mut self, key: &str) -> Vec<Document> {
        let mut field = self.member(key);
        match field.node.as_deref() {
            None => Vec::new(),
            Some(Value::Array(_)) => field.items(),
            Some(_) => {
                field.mismatch("an array [...]");
                Vec::new()
            }
        }
    }

    /// Names of this object's fields, in file order. Counts all of them as read.
    pub fn keys(&mut self) -> Vec<String> {
        let keys: Vec<String> = match self.node.as_deref() {
            Some(Value::Object(o)) => o.keys().cloned().collect(),
            _ => Vec::new(),
        };
        for k in &keys {
            self.mark_used(k);
        }
        keys
    }

    /// Elements of this array (or values of this object), to read one by one.
    pub fn items(&mut self) -> Vec<Document> {
        match self.node.clone().as_deref() {
            Some(Value::Array(a)) => a
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    Document::new(self.file.clone(), Some(Rc::new(v.clone())), format!("{}[{i}]", self.path), self.key.clone(), self.parent_key.clone())
                })
                .collect(),
            Some(Value::Object(_)) => self.keys().iter().map(|k| self.member(k)).collect(),
            _ => Vec::new(),
        }
    }

    /// Reports a problem with a field (unknown id, value out of range...) with file and line.
    pub fn error(&self, key: &str, message: &str) {
        self.report(true, key, message);
    }
    pub fn warn(&self, key: &str, message: &str) {
        self.report(false, key, message);
    }

    fn report(&self, error: bool, key: &str, message: &str) {
        let (k, ctx) = if key.is_empty() { (self.key.as_str(), self.parent_key.as_str()) } else { (key, self.key.as_str()) };
        let line = line_of(&self.file.text, k, ctx);
        let place = if line > 0 { format!("{}:{line}", self.file.name) } else { self.file.name.clone() };
        if error {
            self.file.ok.set(false);
            crate::error!("{place}: {message}");
        } else {
            crate::warn!("{place}: {message}");
        }
    }

    fn mismatch(&self, expected: &str) {
        let field = if self.path.is_empty() { "the root".to_string() } else { format!("'{}'", self.path) };
        self.report(true, "", &format!("{field} should be {expected}"));
    }
}

/// Turns serde's "invalid type: string \"x\", expected i32" into the same words as the C++ version.
fn friendly_expected(e: &str) -> String {
    let expected = match e.find("expected ") {
        Some(i) => e[i + 9..].trim(),
        None => return e.to_string(),
    };
    let out_of_range = e.starts_with("invalid value: integer");
    match expected {
        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" if out_of_range => "a smaller whole number".into(),
        "u8" | "u16" | "u32" | "u64" | "u128" | "usize" if out_of_range => "a positive whole number in range".into(),
        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64" | "u128" | "usize" => {
            "a whole number".into()
        }
        "f32" | "f64" => "a number".into(),
        "a boolean" => "true or false".into(),
        "a string" => "text".into(),
        "a sequence" => "an array [...]".into(),
        "a map" | "struct" => "an object {...}".into(),
        other => other.to_string(),
    }
}

impl Drop for Document {
    /// Reports the fields of this object that nobody read (only if some field was read).
    fn drop(&mut self) {
        if !self.read_by_field.get() {
            return;
        }
        let Some(Value::Object(o)) = self.node.as_deref() else { return };
        let used = self.used.borrow();
        for key in o.keys() {
            if used.iter().any(|k| k == key) {
                continue;
            }
            let place = if self.path.is_empty() { String::new() } else { format!(" in '{}'", self.path) };
            self.report(false, key, &format!("unknown field '{key}'{place} (typo?)"));
        }
    }
}

/// Parses JSON text (a file's name for messages). Broken JSON logs an error with the line and gives a
/// Document that is not ok.
pub fn parse_document(name: &str, text: &str) -> Document {
    let file = Rc::new(DocumentFile { name: name.to_string(), text: text.to_string(), ok: Cell::new(true) });
    match serde_json::from_str::<Value>(text) {
        Ok(root) => Document::new(file, Some(Rc::new(root)), String::new(), String::new(), String::new()),
        Err(e) => {
            file.ok.set(false);
            crate::error!("{name}:{}: broken JSON: {}", e.line(), strip_position(&e.to_string()));
            Document::new(file, None, String::new(), String::new(), String::new())
        }
    }
}

fn strip_position(e: &str) -> &str {
    e.find(" at line ").map(|i| &e[..i]).unwrap_or(e)
}

/// Opens a JSON file to read it field by field. Relative paths: files::asset_path. A missing file or broken
/// JSON logs an error and gives a Document that is not ok (every get returns its fallback).
pub fn open(path: impl AsRef<Path>) -> Document {
    open_file(path.as_ref(), true, false)
}

fn display_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn open_file(path: &Path, report_missing: bool, save: bool) -> Document {
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else if save {
        crate::files::save_path(path)
    } else {
        crate::files::asset_path(path)
    };
    match crate::files::read(&full) {
        Some(text) => parse_document(&display_name(path), &text),
        None => {
            if report_missing {
                crate::error!("cannot open '{}'", full.display());
            }
            Document::missing(&display_name(path))
        }
    }
}

/// Where a save goes: relative paths in files::save_path.
pub fn save_file_path(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        crate::files::save_path(path)
    }
}

/// Reads a whole struct saved with save. Relative paths: files::save_path. None if the file does not
/// exist (first run) or does not fit (logged).
pub fn load<T: DeserializeOwned>(path: impl AsRef<Path>) -> Option<T> {
    let document = open_file(path.as_ref(), false, true);
    if !document.ok() {
        return None;
    }
    document.read()
}

/// Writes a whole struct as JSON, atomically. Relative paths: files::save_path. false if it fails (logged).
pub fn save<T: Serialize + ?Sized>(path: impl AsRef<Path>, value: &T) -> bool {
    match try_to_json(value) {
        Some(text) => crate::files::write(save_file_path(path), &(text + "\n")),
        None => false,
    }
}

fn try_to_json<T: Serialize + ?Sized>(value: &T) -> Option<String> {
    match serde_json::to_string(value) {
        Ok(compact) => Some(pretty(&compact)),
        Err(e) => {
            crate::error!("cannot write JSON: {e}");
            None
        }
    }
}

/// The JSON text that save writes: indented with 2 spaces; arrays of plain values on one line; floats in
/// their shortest form (0.1, not 0.10000000149011612).
pub fn to_json<T: Serialize + ?Sized>(value: &T) -> String {
    try_to_json(value).unwrap_or_default()
}

/// Reads JSON text as T. None (logged) if it is not valid JSON or does not fit.
pub fn from_json<T: DeserializeOwned>(text: &str) -> Option<T> {
    from_json_named(text, "json")
}

pub fn from_json_named<T: DeserializeOwned>(text: &str, name: &str) -> Option<T> {
    match serde_json::from_str::<T>(text) {
        Ok(v) => Some(v),
        Err(e) => {
            crate::error!("{name}:{}: {}", e.line(), strip_position(&e.to_string()));
            None
        }
    }
}

// ---------------------------------------------------------------- pretty printer
// Works on serde_json's compact text, so number tokens keep their exact text.

enum Node<'a> {
    Raw(&'a str),
    Array(Vec<Node<'a>>),
    Object(Vec<(&'a str, Node<'a>)>),
}

struct Scanner<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Scanner<'a> {
    fn peek(&self) -> u8 {
        self.text.as_bytes().get(self.at).copied().unwrap_or(0)
    }
    fn string(&mut self) -> &'a str {
        let start = self.at;
        self.at += 1;
        let bytes = self.text.as_bytes();
        while self.at < bytes.len() {
            match bytes[self.at] {
                b'\\' => self.at += 2,
                b'"' => {
                    self.at += 1;
                    break;
                }
                _ => self.at += 1,
            }
        }
        &self.text[start..self.at.min(self.text.len())]
    }
    fn value(&mut self) -> Node<'a> {
        match self.peek() {
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                while self.peek() != b']' && self.peek() != 0 {
                    items.push(self.value());
                    if self.peek() == b',' {
                        self.at += 1;
                    }
                }
                self.at += 1;
                Node::Array(items)
            }
            b'{' => {
                self.at += 1;
                let mut items = Vec::new();
                while self.peek() != b'}' && self.peek() != 0 {
                    let key = self.string();
                    self.at += 1; // ':'
                    items.push((key, self.value()));
                    if self.peek() == b',' {
                        self.at += 1;
                    }
                }
                self.at += 1;
                Node::Object(items)
            }
            b'"' => Node::Raw(self.string()),
            _ => {
                let start = self.at;
                while !matches!(self.peek(), b',' | b']' | b'}' | 0) {
                    self.at += 1;
                }
                Node::Raw(&self.text[start..self.at])
            }
        }
    }
}

fn print(node: &Node, indent: usize, out: &mut String) {
    let newline = |out: &mut String, level: usize| {
        out.push('\n');
        out.extend(std::iter::repeat(' ').take(level * 2));
    };
    match node {
        Node::Raw(t) => out.push_str(t),
        Node::Object(items) if items.is_empty() => out.push_str("{}"),
        Node::Object(items) => {
            out.push('{');
            for (i, (k, v)) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent + 1);
                out.push_str(k);
                out.push_str(": ");
                print(v, indent + 1, out);
            }
            newline(out, indent);
            out.push('}');
        }
        Node::Array(items) if items.iter().all(|v| matches!(v, Node::Raw(_))) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                print(v, indent, out);
            }
            out.push(']');
        }
        Node::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent + 1);
                print(v, indent + 1, out);
            }
            newline(out, indent);
            out.push(']');
        }
    }
}

fn pretty(compact: &str) -> String {
    let mut scanner = Scanner { text: compact, at: 0 };
    let root = scanner.value();
    let mut out = String::with_capacity(compact.len() * 2);
    print(&root, 0, &mut out);
    out
}
