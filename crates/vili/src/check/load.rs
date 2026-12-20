//! Compile-time file access (M7): `#load`, `#exists` and `#load_directory`, following the
//! official compiler (dev-2026-12, `check_builtin.cpp` `cache_load_file_directive`,
//! `check_load_directive`, `check_load_directory_directive`; `parser.cpp`
//! `determine_path_from_string`).
//!
//! Paths are resolved as upstream does: relative to the directory of the file that
//! contains the directive, `collection:path` relative to a collection, or absolute; `.` and
//! `..` are removed lexically (upstream `path_spelled`), so `../x` may leave the package and
//! the project, as it may upstream when no `-sandbox-root` is given. Vili does not
//! implement `-sandbox-root` (the option is refused).
//!
//! Filesystem safety (Vili-specific, each an explicit error):
//! - only regular files are read (a FIFO, socket or device such as `/dev/zero` is refused
//!   instead of blocking or reading without end); a directory is only listed;
//! - a file larger than [`MAX_LOAD_SIZE`] is refused;
//! - each file is opened once: its type and size are taken from the open handle
//!   (`fstat`), and the same handle is read, so a file replaced between the check and the
//!   read is not mixed up with another;
//! - every access is cached per path for the whole compilation, so one program never sees
//!   two different contents for one path.
//!
//! Dependency tracking: every access is recorded in [`Checked::file_deps`] with what was
//! observed (existence, contents or a directory listing), including paths that did not
//! exist (`#exists` and `#load(..) or_else`), so a later incremental build can tell which
//! directives a file change, creation or deletion affects. `-export-dependencies` writes
//! them in upstream's formats.

use super::*;
use crate::types::TypeKind;
use std::io::Read;

/// The largest file `#load` reads (256 MiB). Upstream has no limit on 64-bit targets.
pub const MAX_LOAD_SIZE: u64 = 256 << 20;

/// What a compile-time directive learnt about a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FileAccess {
    /// Whether it exists (`#exists`).
    Exists,
    /// Its contents (`#load`).
    Contents,
    /// The names and contents of the files in it (`#load_directory`).
    Directory,
}

/// One compile-time file access, for dependency tracking.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FileDep {
    /// The resolved path (absolute, lexically normalized).
    pub path: String,
    pub access: FileAccess,
    /// Whether the path existed.
    pub present: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LoadErr {
    NotExists,
    Permission,
    Invalid,
    NotRegular,
    TooLarge(u64),
}

/// The cached state of one path.
#[derive(Clone, Debug, Default)]
pub(super) struct LoadEntry {
    pub exists: bool,
    pub is_dir: bool,
    pub err: Option<LoadErr>,
    pub data: Option<Rc<[u8]>>,
}

/// Upstream `illegal_import_runes`.
const ILLEGAL_PATH_CHARS: &[char] = &[
    '"', '\'', '`', '\t', '\r', '\n', '\u{b}', '\u{c}', '\\', '!', '$', '%', '^', '&', '*', '(', ')', '=', '[', ']', '{', '}', ';', ':', '#', '|', ',', '<',
    '>', '?',
];

/// Upstream `path_spelled`: an absolute path with `.` and `..` removed lexically.
pub(super) fn spelled(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for elem in path.split('/') {
        match elem {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            e => parts.push(e),
        }
    }
    format!("/{}", parts.join("/"))
}

impl<'a> Checker<'a> {
    /// The resolved path of a compile-time file directive's argument (upstream
    /// `determine_path_from_string` with `in_checker`), or the error message.
    fn load_path(&self, at_off: u32, original: &str) -> Result<String, String> {
        if original.contains('\0') {
            return Err("Invalid path: it contains a NUL byte".into());
        }
        let valid = |s: &str| !s.is_empty() && !s.chars().any(|c| ILLEGAL_PATH_CHARS.contains(&c) || c == '\u{feff}');
        if let Some(rest) = original.strip_prefix('/') {
            if rest.is_empty() || !valid(original) {
                return Err(format!("Invalid path: '{original}'"));
            }
            return Ok(spelled(original));
        }
        let (base_dir, file_str) = match original.find(':') {
            Some(0) => return Err("Expected a collection name".into()),
            Some(i) => {
                let (coll, file_str) = (&original[..i], &original[i + 1..]);
                // `core:runtime` and friends are `base:` (upstream).
                let coll = if coll == "core" && ["runtime", "intrinsics", "builtin"].iter().any(|p| file_str.starts_with(p)) { "base" } else { coll };
                let dir = match coll {
                    "base" | "core" | "vendor" | "shared" => format!("{}{coll}", self.prog.odin_root),
                    "system" => return Err("The library collection 'system' is restrict for 'foreign import'".into()),
                    _ => match self.prog.collections.iter().find(|(n, _)| n == coll) {
                        Some((_, d)) => d.clone(),
                        None => return Err(format!("Unknown library collection: '{coll}'")),
                    },
                };
                (dir, file_str)
            }
            None => {
                let path = self.file_path(self.file.file_of(at_off));
                (path.rsplit_once('/').map_or(String::new(), |p| p.0.to_string()), original)
            }
        };
        if file_str.starts_with('/') || !valid(file_str) {
            return Err(format!("Invalid import path: '{file_str}'"));
        }
        let joined = format!("{}/{}", base_dir.trim_end_matches('/'), file_str.trim_end_matches('/'));
        Ok(spelled(&joined))
    }

    /// The cached state of `path`, read (contents and all) on first use.
    fn load_entry(&mut self, path: &str) -> LoadEntry {
        if let Some(e) = self.load_cache.get(path) {
            return e.clone();
        }
        let e = read_entry(path);
        self.load_cache.insert(path.to_string(), e.clone());
        e
    }

    fn note_dep(&mut self, path: &str, access: FileAccess, present: bool) {
        let d = FileDep { path: path.to_string(), access, present };
        if self.file_deps_seen.insert(d.clone()) {
            self.out.file_deps.push(d);
        }
    }

    /// The constant string argument of a file directive, or an error at it.
    fn path_arg(&mut self, dname: &str, a: &Expr) -> PResult<String> {
        let o = self.expr(a, None)?;
        // Upstream `is_type_string`: every string type.
        let Some(ConstVal::Str(s)) =
            o.val.as_ref().filter(|_| matches!(o.ty.core(), Core::String | Core::UntypedString | Core::Cstring | Core::String16 | Core::Cstring16))
        else {
            if o.val.is_some() {
                return err(at(a.span), Category::TypeMismatch, format!("'#{dname}' expected a constant string, got {}", self.tname(o.ty)));
            }
            return err(at(a.span), Category::InvalidOp, format!("'#{dname}' expected a constant string argument"));
        };
        match std::str::from_utf8(s) {
            Ok(s) => Ok(s.to_string()),
            Err(_) => err(at(a.span), Category::InvalidOp, format!("'#{dname}' expected a constant string argument")),
        }
    }

    /// `#exists(path)`: an untyped boolean constant (never an error for a missing file).
    pub(super) fn exists_directive(&mut self, e: &Expr, args: &[ExprId]) -> PResult<Operand> {
        let [a] = args else {
            return err(close_paren(e.span), Category::ArgCount, format!("'#exists' expects 1 argument, got {}", args.len()));
        };
        let a = self.ex(*a);
        let original = self.path_arg("exists", a).map_err(|mut d| {
            d.msg = "'#exists' expected a constant string argument".into();
            d
        })?;
        let exists = match self.load_path(e.span.lo, &original) {
            Ok(path) => {
                let entry = self.load_entry(&path);
                let ok = entry.exists && entry.err.is_none();
                self.note_dep(&path, FileAccess::Exists, entry.exists);
                ok
            }
            Err(_) => false,
        };
        Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(exists))))
    }

    /// `#load(path)` / `#load(path, T)`: the file's contents as a constant of type `[]u8`,
    /// the hint (a string or a slice of a load-safe type), or `T`. `Ok(None)` when the file
    /// is missing and `must_exist` is false (the left side of `or_else`).
    pub(super) fn load_directive(&mut self, e: &Expr, args: &[ExprId], hint: Option<TypeId>, must_exist: bool) -> PResult<Option<Operand>> {
        let (ty, data) = self.load_typed(e, args, hint, must_exist, "load")?;
        Ok(data.map(|d| Operand::value(ty, Some(ConstVal::Str(d)))))
    }

    /// The type of a `#load` and, when it could be read, its contents.
    fn load_typed(&mut self, e: &Expr, args: &[ExprId], hint: Option<TypeId>, must_exist: bool, dname: &str) -> PResult<(TypeId, Option<Rc<[u8]>>)> {
        if args.is_empty() || args.len() > 2 {
            let pos = if args.is_empty() { close_paren(e.span) } else { at(self.ex(args[0]).span) };
            return err(pos, Category::ArgCount, format!("'#load' expects 1 or 2 arguments, got {}", args.len()));
        }
        let a = self.ex(args[0]);
        let original = self.path_arg("load", a)?;
        let mut ty = self.out.tt.slice(TypeId::int(crate::types::IntTy::U8));
        if args.len() == 2 {
            let te = self.ex(args[1]);
            let t = self.resolve_type(te)?;
            if !self.valid_load_type(t)? {
                return err(
                    at(te.span),
                    Category::TypeMismatch,
                    format!("'#load' invalid type, expected a string, or slice of simple types, got {}", self.tname(t)),
                );
            }
            ty = t;
        } else if let Some(h) = hint
            && self.valid_load_type(h)?
        {
            ty = h;
        }
        let path = match self.load_path(e.span.lo, &original) {
            Ok(p) => p,
            Err(msg) if must_exist => return err(at(e.span), Category::Syntax, msg),
            Err(_) => return Ok((ty, None)),
        };
        let entry = self.load_entry(&path);
        self.note_dep(&path, FileAccess::Contents, entry.exists);
        let fail = |reason: String| err(at(e.span), Category::Io, format!("Failed to `#{dname}` file: {path}; {reason}"));
        if entry.is_dir && entry.err.is_none() {
            let msg = if dname == "load" { "it is a directory, use `#load_directory` instead" } else { "it is a directory" };
            return if must_exist { fail(msg.into()) } else { Ok((ty, None)) };
        }
        match entry.err {
            None => {}
            Some(_) if !must_exist => return Ok((ty, None)),
            Some(LoadErr::NotExists) => return fail("file cannot be found".into()),
            Some(LoadErr::Permission) => return fail("file permissions problem".into()),
            Some(LoadErr::Invalid) => return fail("invalid file or cannot be found".into()),
            Some(LoadErr::NotRegular) => {
                return err(at(e.span), Category::Unsupported, format!("Failed to `#{dname}` file: {path}; Vili reads only regular files at compile time"));
            }
            Some(LoadErr::TooLarge(n)) => {
                return err(
                    at(e.span),
                    Category::Unsupported,
                    format!("Failed to `#{dname}` file: {path}; it is {n} bytes, more than the {} MiB Vili loads at compile time", MAX_LOAD_SIZE >> 20),
                );
            }
        }
        Ok((ty, Some(entry.data.unwrap_or_else(|| Rc::from(&[][..])))))
    }

    /// `#load(path) or_else default` (upstream `check_or_else_expr`'s edge case): no error
    /// when the file cannot be read; the default must be a constant (or diverge), and is
    /// not checked when it is itself a `#load` and the first one succeeded.
    pub(super) fn load_or_else(&mut self, e: &Expr, x: &Expr, y: ExprId, hint: Option<TypeId>) -> PResult<Operand> {
        let ExprKind::Directive { args, .. } = x.kind else { unreachable!("checked by the caller") };
        let args = self.ls(args).to_vec();
        let (ty, data) = self.load_typed(x, &args, hint, false, "load")?;
        let ye = self.ex(y);
        let y_is_load = matches!(ye.kind, ExprKind::Directive { name, .. } if self.nm(&name) == "load");
        let mut yval = None;
        if !(y_is_load && data.is_some()) {
            let yo = self.expr(ye, Some(ty))?;
            let diverging = matches!(yo.kind, OpKind::NoValue) && self.is_diverging(ye);
            if !diverging {
                self.expect_value_for(ye, &yo, ty)?;
                self.convert(ye, &yo, ty, "or_else")?;
                let ys = strip_parens(self.file, ye);
                let constant = yo.val.is_some()
                    || self.is_const_compound(ys)
                    || matches!(ys.kind, ExprKind::Ident(_) | ExprKind::Selector { .. })
                        && self.out.ident(ys.id).is_some_and(|s| matches!(self.out.syms[s].kind, SymKind::ConstExpr { .. }));
                if !constant {
                    return err(
                        at(ye.span),
                        Category::InvalidOp,
                        "expected a constant expression on the right-hand side of 'or_else' in conjuction with '#load'",
                    );
                }
                yval = yo.val.clone();
            }
        }
        match data {
            Some(d) => Ok(Operand::value(ty, Some(ConstVal::Str(d)))),
            None => {
                // The default is the value: lowered from `y` when it is not a plain constant
                // (a constant compound literal; `nil` is not a constant, as upstream).
                if yval.is_none() {
                    let k = self.out.key(e.id.0);
                    self.out.load_fallbacks.insert(k);
                }
                Ok(Operand::value(ty, yval))
            }
        }
    }

    /// `#load_directory(path)` (upstream `check_load_directory_directive`): a
    /// `[]runtime.Load_Directory_File` of the regular files directly in the directory,
    /// sorted by name (subdirectories are skipped).
    pub(super) fn load_directory_directive(&mut self, e: &Expr, args: &[ExprId]) -> PResult<Operand> {
        if args.len() != 1 {
            let pos = if args.is_empty() { close_paren(e.span) } else { at(self.ex(args[0]).span) };
            return err(pos, Category::ArgCount, format!("'#load_directory' expects 1 argument, got {}", args.len()));
        }
        let a = self.ex(args[0]);
        let original = self.path_arg("load_directory", a)?;
        let path = match self.load_path(e.span.lo, &original) {
            Ok(p) => p,
            Err(msg) => return err(at(e.span), Category::Syntax, msg),
        };
        let fail = |cat, what: &str| err(at(e.span), cat, format!("load_directory error - {what}: {original}"));
        // One open directory handle; each entry is then opened (and classified) once.
        let rd = match std::fs::read_dir(&path) {
            Ok(rd) => rd,
            Err(err) => {
                self.note_dep(&path, FileAccess::Directory, false);
                return match err.kind() {
                    std::io::ErrorKind::NotFound => fail(Category::Io, "path does not exist"),
                    std::io::ErrorKind::NotADirectory => fail(Category::Io, "expected a directory, got a file"),
                    std::io::ErrorKind::PermissionDenied => fail(Category::Io, "unknown error whilst reading path,"),
                    _ => fail(Category::Io, "unknown error whilst reading path"),
                };
            }
        };
        self.note_dep(&path, FileAccess::Directory, true);
        let mut names: Vec<String> = Vec::new();
        for ent in rd {
            let Ok(ent) = ent else { return fail(Category::Io, "unknown error whilst reading path") };
            match ent.file_name().into_string() {
                Ok(n) => names.push(n),
                Err(_) => return fail(Category::Unsupported, "a file name is not valid UTF-8 in"),
            }
        }
        if names.is_empty() {
            return fail(Category::Io, "empty directory");
        }
        names.sort();
        let mut files: Vec<(Rc<str>, Rc<[u8]>)> = Vec::new();
        for n in names {
            let full = format!("{path}/{n}");
            let entry = self.load_entry(&full);
            if entry.is_dir {
                continue;
            }
            self.note_dep(&full, FileAccess::Contents, entry.exists);
            match entry.err {
                None => files.push((n.into(), entry.data.unwrap_or_else(|| Rc::from(&[][..])))),
                Some(LoadErr::NotRegular) => {
                    return err(
                        at(e.span),
                        Category::Unsupported,
                        format!("Failed to `#load_directory` file: {full}; Vili reads only regular files at compile time"),
                    );
                }
                Some(LoadErr::TooLarge(n)) => {
                    return err(
                        at(e.span),
                        Category::Unsupported,
                        format!(
                            "Failed to `#load_directory` file: {full}; it is {n} bytes, more than the {} MiB Vili loads at compile time",
                            MAX_LOAD_SIZE >> 20
                        ),
                    );
                }
                // An entry that vanished since the listing is skipped, as upstream's `stat`.
                Some(LoadErr::NotExists) => {}
                Some(LoadErr::Permission) => {
                    return err(at(e.span), Category::Io, format!("Failed to `#load_directory` file: {full}; file permissions problem"));
                }
                Some(LoadErr::Invalid) => {
                    return err(at(e.span), Category::Io, format!("Failed to `#load_directory` file: {full}; invalid file or cannot be found"));
                }
            }
        }
        if files.is_empty() {
            self.out
                .warnings
                .push((e.span.lo, format!("load_directory - directory holds only subdirectories, which are not loaded, so the result is empty: {original}")));
        }
        let file_ty = self.runtime_type("Load_Directory_File", e.span)?;
        let ty = self.out.tt.slice(file_ty);
        let k = self.out.key(e.id.0);
        self.out.load_dirs.insert(k, (file_ty, files.into()));
        Ok(Operand::value(ty, None))
    }

    /// `#load_hash(path, kind)` and `#hash(text, kind)`: an untyped integer constant.
    pub(super) fn hash_directive(&mut self, e: &Expr, args: &[ExprId], load: bool) -> PResult<Operand> {
        let dname = if load { "load_hash" } else { "hash" };
        if args.len() != 2 {
            let pos = if args.is_empty() { close_paren(e.span) } else { at(self.ex(args[0]).span) };
            return err(pos, Category::ArgCount, format!("'#{dname}' expects 2 argument, got {}", args.len()));
        }
        let (a0, a1) = (self.ex(args[0]), self.ex(args[1]));
        let first = self.path_arg(dname, a0)?;
        let kind = self.path_arg(dname, a1)?;
        let data: Rc<[u8]> = if load {
            let (_, d) = self.load_typed(e, &args[..1], None, true, "load_hash")?;
            d.expect("a file that must exist")
        } else {
            Rc::from(first.as_bytes())
        };
        let Some(h) = hash_of(&kind, &data) else {
            return err(
                at(e.span),
                Category::InvalidOp,
                format!("Invalid hash kind passed to `#{dname}`, got: {kind}\n\tAvailable hash kinds:\n\t{}", HASH_KINDS.join("\n\t")),
            );
        };
        Ok(Operand::value(TypeId::UNTYPED_INT, Some(ConstVal::Int(BigInt::from_i128(h as i128)))))
    }

    /// Upstream `is_valid_type_for_load`: a string, or a slice of a load-safe type.
    fn valid_load_type(&mut self, t: TypeId) -> PResult<bool> {
        if matches!(t.core(), Core::String | Core::String16) {
            return Ok(true);
        }
        match self.base_kind(t) {
            Some(TypeKind::Slice(e)) => self.load_safe(e),
            _ => Ok(false),
        }
    }

    /// Upstream `is_type_load_safe`: plain data with no pointers.
    fn load_safe(&mut self, t: TypeId) -> PResult<bool> {
        let mut t = t;
        // `core_array_type`: through arrays (and enumerated arrays, `#simd`).
        while let Some(TypeKind::Array { elem, .. } | TypeKind::EnumArray { elem, .. } | TypeKind::Simd { elem, .. }) = self.base_kind(t) {
            t = elem;
        }
        Ok(match self.base_kind(t) {
            // An enum's core type is its backing integer.
            Some(TypeKind::Enum(_)) => true,
            // So is a `bit_field`'s (upstream `core_type`; M7, core:rexcode tables).
            Some(TypeKind::BitField(bf)) => self.load_safe(bf.backing)?,
            Some(TypeKind::BitSet { underlying, .. }) => match underlying {
                Some(u) => self.load_safe(u)?,
                None => true,
            },
            Some(TypeKind::Struct(st)) if st.soa.is_none() => {
                for f in st.fields.iter() {
                    if !self.load_safe(f.ty)? {
                        return Ok(false);
                    }
                }
                self.out.tt.size_of(t).is_ok_and(|s| s > 0)
            }
            Some(TypeKind::Union(u)) => {
                for &v in u.variants.iter() {
                    if !self.load_safe(v)? {
                        return Ok(false);
                    }
                }
                self.out.tt.size_of(t).is_ok_and(|s| s > 0)
            }
            Some(TypeKind::Predeclared | TypeKind::Named { .. }) | None => {
                // Basic types: booleans and numbers (upstream `BasicFlag_Numeric`: integers,
                // runes, floats of every width and byte order, complex and quaternion).
                t.is_boolean() || t.is_number() || t.is_complex_like()
            }
            Some(_) => false,
        })
    }
}

/// Open, classify and read `path` (one handle; see the module documentation).
fn read_entry(path: &str) -> LoadEntry {
    let mut e = LoadEntry::default();
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(err) => {
            e.err = Some(match err.kind() {
                std::io::ErrorKind::NotFound => LoadErr::NotExists,
                std::io::ErrorKind::PermissionDenied => LoadErr::Permission,
                _ => LoadErr::Invalid,
            });
            // A path whose parent is not a directory (`file.txt/x`) does not exist.
            if err.kind() == std::io::ErrorKind::NotADirectory {
                e.err = Some(LoadErr::NotExists);
            }
            return e;
        }
    };
    let meta = match file.metadata() {
        Ok(m) => m,
        Err(_) => {
            e.err = Some(LoadErr::Invalid);
            return e;
        }
    };
    e.exists = true;
    if meta.is_dir() {
        e.is_dir = true;
        return e;
    }
    if !meta.is_file() {
        e.err = Some(LoadErr::NotRegular);
        return e;
    }
    if meta.len() > MAX_LOAD_SIZE {
        e.err = Some(LoadErr::TooLarge(meta.len()));
        return e;
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    // At most one byte more than allowed: a file that grew past the limit is refused too.
    match file.take(MAX_LOAD_SIZE + 1).read_to_end(&mut buf) {
        Ok(n) if n as u64 > MAX_LOAD_SIZE => e.err = Some(LoadErr::TooLarge(n as u64)),
        Ok(_) => e.data = Some(Rc::from(buf)),
        Err(_) => e.err = Some(LoadErr::Invalid),
    }
    e
}

/// Hash kinds of `#hash` and `#load_hash` (upstream `check_hash_kind`).
const HASH_KINDS: [&str; 9] = ["adler32", "crc32", "crc64", "fnv32", "fnv64", "fnv32a", "fnv64a", "murmur32", "murmur64"];

/// The hashes of upstream `check_hash_kind` (`gb.h` and `common.cpp`), bit for bit.
fn hash_of(kind: &str, d: &[u8]) -> Option<u64> {
    Some(match kind {
        "adler32" => {
            let (mut a, mut b) = (1u32, 0u32);
            for chunk in d.chunks(5552) {
                for &x in chunk {
                    a += x as u32;
                    b += a;
                }
                a %= 65521;
                b %= 65521;
            }
            ((b << 16) | a) as u64
        }
        "crc32" => {
            let mut r = !0u32;
            for &c in d {
                let mut t = (r ^ c as u32) & 0xff;
                for _ in 0..8 {
                    t = if t & 1 != 0 { (t >> 1) ^ 0xEDB8_8320 } else { t >> 1 };
                }
                r = (r >> 8) ^ t;
            }
            !r as u64
        }
        "crc64" => {
            // gb.h's table is the MSB-first ECMA-182 table, indexed as a reflected CRC.
            let mut r = !0u64;
            for &c in d {
                let mut t = ((r ^ c as u64) & 0xff) << 56;
                for _ in 0..8 {
                    t = if t >> 63 != 0 { (t << 1) ^ 0x42F0_E1EB_A9EA_3693 } else { t << 1 };
                }
                r = (r >> 8) ^ t;
            }
            !r
        }
        "fnv32" => d.iter().fold(0x811c_9dc5u32, |h, &c| h.wrapping_mul(0x0100_0193) ^ c as u32) as u64,
        "fnv64" => d.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &c| h.wrapping_mul(0x0000_0100_0000_01b3) ^ c as u64),
        "fnv32a" => d.iter().fold(0x811c_9dc5u32, |h, &c| (h ^ c as u32).wrapping_mul(0x0100_0193)) as u64,
        "fnv64a" => d.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &c| (h ^ c as u64).wrapping_mul(0x0000_0100_0000_01b3)),
        "murmur32" => murmur32(d, 0x9747_b28c) as u64,
        "murmur64" => murmur64(d, 0x9747_b28c),
        _ => return None,
    })
}

fn murmur32(d: &[u8], seed: u32) -> u32 {
    let (c1, c2) = (0xcc9e_2d51u32, 0x1b87_3593u32);
    let mut h = seed;
    let (blocks, tail) = d.as_chunks::<4>();
    for b in blocks {
        let k = u32::from_le_bytes(*b).wrapping_mul(c1).rotate_left(15).wrapping_mul(c2);
        h ^= k;
        h = h.rotate_left(13).wrapping_mul(5).wrapping_add(0xe654_6b64);
    }
    if !tail.is_empty() {
        let mut k1 = 0u32;
        for (i, &t) in tail.iter().enumerate() {
            k1 ^= (t as u32) << (8 * i);
        }
        h ^= k1.wrapping_mul(c1).rotate_left(15).wrapping_mul(c2);
    }
    h ^= d.len() as u32;
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

fn murmur64(d: &[u8], seed: u64) -> u64 {
    let m = 0xc6a4_a793_5bd1_e995u64;
    let mut h = seed ^ (d.len() as u64).wrapping_mul(m);
    let (blocks, tail) = d.as_chunks::<8>();
    for b in blocks {
        let mut k = u64::from_le_bytes(*b).wrapping_mul(m);
        k ^= k >> 47;
        h ^= k.wrapping_mul(m);
        h = h.wrapping_mul(m);
    }
    if !tail.is_empty() {
        for (i, &t) in tail.iter().enumerate() {
            h ^= (t as u64) << (8 * i);
        }
        h = h.wrapping_mul(m);
    }
    h ^= h >> 47;
    h = h.wrapping_mul(m);
    h ^ (h >> 47)
}
