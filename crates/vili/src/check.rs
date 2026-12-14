//! Name resolution, constant evaluation and type checking for the M1 subset.
//!
//! Output is a set of side tables keyed by `ExprId` (types, constant values,
//! resolved symbols, call targets) plus symbol / procedure / global tables. The
//! lowering pass reads these tables; it never re-derives a semantic fact.
//!
//! Rules and diagnostic positions were checked against the official compiler
//! (dev-2026-12); see docs/M1-SUBSET.md. Integer constants are folded at 128-bit
//! precision; anything beyond that is reported as unsupported instead of being
//! computed incorrectly.

use crate::ast::*;
use crate::bignum::{BigInt, Rat};
use crate::source::{Category, Diag, PResult, Span};
use crate::types::{ConstVal, FVal, IntTy, Type};
use std::collections::HashMap;
use std::rc::Rc;

pub type SymId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Local,
    Global(usize),
}

#[derive(Clone, Debug)]
pub enum SymKind {
    Const {
        ty: Type,
        val: ConstVal,
    },
    TypeName(Type),
    Var {
        ty: Type,
        storage: Storage,
        mutable: bool,
        is_param: bool,
    },
    Proc(usize),
    ForeignLib(usize),
    /// A predeclared Odin identifier outside the subset (e.g. `string`, `len`).
    Unsupported,
    /// Package-level declaration not yet resolved (index into `File::decls`).
    Pending(usize),
    /// Resolution in progress (used to detect cycles).
    InProgress,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub name: String,
    pub span: Span,
    pub kind: SymKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cc {
    Odin,
    C,
}

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub name: String,
    pub link_name: String,
    pub cc: Cc,
    pub params: Vec<Type>,
    pub param_names: Vec<String>,
    pub param_syms: Vec<SymId>,
    pub result: Option<Type>,
    pub diverging: bool,
    pub c_vararg: bool,
    pub foreign: bool,
    pub export: bool,
    /// Index of the declaring `Decl::Proc` (None for foreign procedures).
    pub decl: Option<usize>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct GlobalInfo {
    pub name: String,
    pub link_name: String,
    pub ty: Type,
    pub init: Option<ConstVal>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CallTarget {
    Proc(usize),
    Convert(Type),
}

pub struct Checked {
    pub types: Vec<Type>,
    pub consts: Vec<Option<ConstVal>>,
    pub idents: Vec<Option<SymId>>,
    pub calls: Vec<Option<CallTarget>>,
    pub syms: Vec<Symbol>,
    pub procs: Vec<ProcInfo>,
    pub globals: Vec<GlobalInfo>,
    pub foreign_libs: Vec<String>,
    /// Symbol declared by each local name, keyed by the name's span start.
    pub decl_syms: HashMap<u32, SymId>,
    pub main_proc: usize,
}

#[derive(Clone, Debug)]
enum OpKind {
    Value,
    NoValue,
    TypeExpr(Type),
    ProcRef,
}

#[derive(Clone, Debug)]
struct Operand {
    ty: Type,
    val: Option<ConstVal>,
    kind: OpKind,
}

impl Operand {
    fn value(ty: Type, val: Option<ConstVal>) -> Operand {
        Operand { ty, val, kind: OpKind::Value }
    }
    fn invalid() -> Operand {
        Operand { ty: Type::Invalid, val: None, kind: OpKind::Value }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BreakKind {
    Loop,
    Switch,
    /// A labeled `if` or block: only `break label` may target it.
    Block,
}

#[derive(Clone, Debug)]
struct Breakable {
    label: Option<String>,
    kind: BreakKind,
}

fn err<T>(span: Span, cat: Category, msg: impl Into<String>) -> PResult<T> {
    Err(Diag::new(span, cat, msg))
}

fn at(span: Span) -> Span {
    Span { lo: span.lo, hi: span.lo + 1 }
}

const UNSUPPORTED_BUILTINS: &[&str] = &[
    "string",
    "any",
    "rawptr",
    "typeid",
    "nil",
    "i128",
    "u128",
    "f16",
    "b8",
    "b16",
    "b32",
    "b64",
    "complex32",
    "complex64",
    "complex128",
    "quaternion64",
    "quaternion128",
    "quaternion256",
    "i16le",
    "i32le",
    "i64le",
    "i128le",
    "u16le",
    "u32le",
    "u64le",
    "u128le",
    "i16be",
    "i32be",
    "i64be",
    "i128be",
    "u16be",
    "u32be",
    "u64be",
    "u128be",
    "f16le",
    "f32le",
    "f64le",
    "f16be",
    "f32be",
    "f64be",
    "len",
    "cap",
    "size_of",
    "align_of",
    "offset_of",
    "type_of",
    "type_info_of",
    "typeid_of",
    "min",
    "max",
    "abs",
    "clamp",
    "swizzle",
    "complex",
    "quaternion",
    "real",
    "imag",
    "jmag",
    "kmag",
    "conj",
    "expand_values",
    "soa_zip",
    "soa_unzip",
    "raw_data",
    "make",
    "new",
    "delete",
    "free",
    "append",
    "copy",
    "panic",
    "assert",
    "unreachable",
    "card",
    "transmute",
    "ODIN_OS",
    "ODIN_ARCH",
    "ODIN_DEBUG",
];

pub fn check(file: &File) -> PResult<Checked> {
    let n = file.expr_count as usize;
    let mut c = Checker {
        file,
        out: Checked {
            types: vec![Type::Invalid; n],
            consts: vec![None; n],
            idents: vec![None; n],
            calls: vec![None; n],
            syms: Vec::new(),
            procs: Vec::new(),
            globals: Vec::new(),
            foreign_libs: Vec::new(),
            decl_syms: HashMap::new(),
            main_proc: 0,
        },
        scopes: Vec::new(),
        breakables: Vec::new(),
        cur_result: None,
    };
    c.run()?;
    Ok(c.out)
}

struct Checker<'a> {
    file: &'a File,
    out: Checked,
    scopes: Vec<HashMap<String, SymId>>,
    breakables: Vec<Breakable>,
    cur_result: Option<Type>,
}

impl<'a> Checker<'a> {
    fn add_sym(&mut self, name: &str, span: Span, kind: SymKind) -> SymId {
        self.out.syms.push(Symbol { name: name.to_string(), span, kind });
        self.out.syms.len() - 1
    }

    fn declare(&mut self, name: &Name, kind: SymKind) -> PResult<SymId> {
        if name.name == "_" {
            // The blank identifier declares nothing.
            return Ok(self.add_sym("_", name.span, kind));
        }
        if self.scopes.last().unwrap().contains_key(&name.name) {
            return err(at(name.span), Category::Redeclared, format!("Redeclaration of '{}' in this scope", name.name));
        }
        let id = self.add_sym(&name.name, name.span, kind);
        self.scopes.last_mut().unwrap().insert(name.name.clone(), id);
        Ok(id)
    }

    fn lookup(&self, name: &str) -> Option<SymId> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }

    fn universe(&mut self) {
        let mut scope = HashMap::new();
        let types: &[(&str, Type)] = &[
            ("i8", Type::Int(IntTy::I8)),
            ("i16", Type::Int(IntTy::I16)),
            ("i32", Type::Int(IntTy::I32)),
            ("i64", Type::Int(IntTy::I64)),
            ("u8", Type::Int(IntTy::U8)),
            ("byte", Type::Int(IntTy::U8)),
            ("u16", Type::Int(IntTy::U16)),
            ("u32", Type::Int(IntTy::U32)),
            ("u64", Type::Int(IntTy::U64)),
            ("int", Type::Int(IntTy::Int)),
            ("uint", Type::Int(IntTy::Uint)),
            ("uintptr", Type::Int(IntTy::Uintptr)),
            ("rune", Type::Int(IntTy::Rune)),
            ("bool", Type::Bool),
            ("f32", Type::F32),
            ("f64", Type::F64),
            ("cstring", Type::Cstring),
        ];
        for (n, t) in types {
            let id = self.add_sym(n, Span::default(), SymKind::TypeName(*t));
            scope.insert(n.to_string(), id);
        }
        for (n, v) in [("true", true), ("false", false)] {
            let id = self.add_sym(n, Span::default(), SymKind::Const { ty: Type::UntypedBool, val: ConstVal::Bool(v) });
            scope.insert(n.to_string(), id);
        }
        for n in UNSUPPORTED_BUILTINS {
            let id = self.add_sym(n, Span::default(), SymKind::Unsupported);
            scope.insert(n.to_string(), id);
        }
        self.scopes.push(scope);
    }

    fn run(&mut self) -> PResult<()> {
        self.universe();
        self.scopes.push(HashMap::new());
        if self.file.package.name != "main" {
            return err(at(self.file.package.span), Category::Unsupported, "only 'package main' is supported by Vili (M1 subset)");
        }
        // Pass 1: declare every package-level name (order independent, as in Odin).
        let mut foreign_procs: Vec<(usize, usize)> = Vec::new();
        for (di, d) in self.file.decls.iter().enumerate() {
            match d {
                Decl::Const { name, .. } => {
                    self.declare(name, SymKind::Pending(di))?;
                }
                Decl::Proc { name, .. } => {
                    self.declare(name, SymKind::Pending(di))?;
                }
                Decl::Var { names, .. } => {
                    for nm in names {
                        self.declare(nm, SymKind::Pending(di))?;
                    }
                }
                Decl::ForeignImport { name, path, path_span } => {
                    let ok = path == "system:System" || path == "system:c" || path.ends_with(".o") || path.ends_with(".a");
                    if !ok {
                        return err(at(*path_span), Category::Unsupported, format!("foreign import path {path:?} is not supported by Vili (M1 subset)"));
                    }
                    self.out.foreign_libs.push(path.clone());
                    let lib = self.out.foreign_libs.len() - 1;
                    self.declare(name, SymKind::ForeignLib(lib))?;
                }
                Decl::ForeignBlock { procs, .. } => {
                    for (pi, (name, _)) in procs.iter().enumerate() {
                        self.declare(name, SymKind::Pending(usize::MAX))?;
                        foreign_procs.push((di, pi));
                    }
                }
            }
        }
        // Foreign procedures: check the library name and signatures.
        for (di, pi) in foreign_procs {
            let Decl::ForeignBlock { lib, procs } = &self.file.decls[di] else { unreachable!() };
            match self.lookup(&lib.name).map(|s| &self.out.syms[s].kind) {
                Some(SymKind::ForeignLib(_)) => {}
                Some(_) => return err(at(lib.span), Category::TypeMismatch, format!("'{}' is not a foreign library", lib.name)),
                None => return err(at(lib.span), Category::Undeclared, format!("Undeclared name: {}", lib.name)),
            }
            let (name, lit) = &procs[pi];
            let pid = self.proc_signature(name, lit, &[], None, true)?;
            let sym = self.lookup(&name.name).unwrap();
            self.out.syms[sym].kind = SymKind::Proc(pid);
        }
        // Pass 2: resolve all remaining package-level declarations.
        let pkg: Vec<SymId> = self.scopes[1].values().copied().collect();
        let mut pkg_sorted = pkg;
        pkg_sorted.sort();
        for s in pkg_sorted {
            self.resolve_sym(s)?;
        }
        // Pass 3: procedure bodies, in declaration order.
        for pid in 0..self.out.procs.len() {
            if let Some(di) = self.out.procs[pid].decl {
                self.check_body(pid, di)?;
            }
        }
        match self.scopes[1].get("main").map(|s| &self.out.syms[*s].kind) {
            Some(SymKind::Proc(p)) => {
                let p = &self.out.procs[*p];
                if !p.params.is_empty() || p.result.is_some() || p.cc != Cc::Odin || p.c_vararg {
                    return err(at(p.span), Category::TypeMismatch, "'main' must be 'proc()' with no parameters or results");
                }
            }
            _ => return err(Span::new(0, 1), Category::Undeclared, "Undefined entry point procedure 'main'"),
        }
        let main_sym = self.scopes[1]["main"];
        let SymKind::Proc(mp) = self.out.syms[main_sym].kind else { unreachable!() };
        self.out.main_proc = mp;
        Ok(())
    }

    /// Resolve a package-level symbol on demand (constants may refer to later constants).
    fn resolve_sym(&mut self, s: SymId) -> PResult<()> {
        let di = match self.out.syms[s].kind {
            SymKind::Pending(di) => di,
            SymKind::InProgress => {
                let sp = self.out.syms[s].span;
                return err(at(sp), Category::InvalidOp, format!("Cyclic reference to '{}'", self.out.syms[s].name));
            }
            _ => return Ok(()),
        };
        self.out.syms[s].kind = SymKind::InProgress;
        // Package-level declarations are resolved in the package scope only.
        let saved = self.scopes.split_off(2);
        let saved_breaks = std::mem::take(&mut self.breakables);
        let saved_result = self.cur_result.take();
        let r = self.resolve_decl(s, di);
        self.scopes.extend(saved);
        self.breakables = saved_breaks;
        self.cur_result = saved_result;
        r
    }

    fn resolve_decl(&mut self, s: SymId, di: usize) -> PResult<()> {
        let file = self.file;
        match &file.decls[di] {
            Decl::Const { ty, value, .. } => {
                let kind = self.const_decl(ty.as_ref(), value)?;
                self.out.syms[s].kind = kind;
            }
            Decl::Proc { name, attrs, lit } => {
                let pid = self.proc_signature(name, lit, attrs, Some(di), false)?;
                self.out.syms[s].kind = SymKind::Proc(pid);
            }
            Decl::Var { names, ty, values, span } => {
                // All names of one declaration are resolved together.
                let syms: Vec<SymId> = names.iter().map(|n| self.scopes[1].get(&n.name).copied().unwrap_or(s)).collect();
                for &os in &syms {
                    self.out.syms[os].kind = SymKind::InProgress;
                }
                let declared = match ty {
                    Some(t) => Some(self.resolve_type(t)?),
                    None => None,
                };
                if !values.is_empty() && values.len() != names.len() {
                    return err(at(names[0].span), Category::ArgCount, format!("Assignment count mismatch '{}' = '{}'", names.len(), values.len()));
                }
                if values.is_empty() && declared.is_none() {
                    return err(at(*span), Category::Syntax, "Expected a type or a value in the declaration");
                }
                for (i, nm) in names.iter().enumerate() {
                    let (gty, init) = if let Some(v) = values.get(i) {
                        let op = self.expr(v, declared)?;
                        let t = match declared {
                            Some(t) => t,
                            None => self.default_type_of(v, &op)?,
                        };
                        self.convert(v, &op, t, "variable declaration")?;
                        let Some(cv) = self.out.consts[v.id as usize].clone() else {
                            return err(
                                at(v.span),
                                Category::Unsupported,
                                "global variable initializers that are not constant are not supported by Vili (M1 subset)",
                            );
                        };
                        (t, Some(cv))
                    } else {
                        (declared.unwrap(), None)
                    };
                    self.check_storable(gty, nm.span)?;
                    self.out.globals.push(GlobalInfo { name: nm.name.clone(), link_name: format!("main.{}", nm.name), ty: gty, init });
                    let gi = self.out.globals.len() - 1;
                    self.out.syms[syms[i]].kind = SymKind::Var { ty: gty, storage: Storage::Global(gi), mutable: true, is_param: false };
                }
            }
            _ => unreachable!("not a pending declaration"),
        }
        Ok(())
    }

    fn const_decl(&mut self, ty: Option<&Expr>, value: &Expr) -> PResult<SymKind> {
        let declared = match ty {
            Some(t) => Some(self.resolve_type(t)?),
            None => None,
        };
        let op = self.expr(value, declared)?;
        match op.kind {
            OpKind::TypeExpr(t) if declared.is_none() => return Ok(SymKind::TypeName(t)),
            OpKind::TypeExpr(_) => return err(at(value.span), Category::TypeMismatch, "a type cannot be the value of a typed constant"),
            OpKind::ProcRef => return err(at(value.span), Category::Unsupported, "procedure aliases are not supported by Vili (M1 subset)"),
            OpKind::NoValue => return err(at(value.span), Category::TypeMismatch, "Expected a constant value"),
            OpKind::Value => {}
        }
        let Some(_) = op.val else {
            return err(at(value.span), Category::TypeMismatch, "Expected a constant value for this constant declaration");
        };
        let t = match declared {
            Some(t) => {
                self.convert(value, &op, t, "constant declaration")?;
                t
            }
            None => op.ty,
        };
        let val = self.out.consts[value.id as usize].clone().or(op.val).unwrap();
        if t == Type::UntypedString {
            return err(at(value.span), Category::Unsupported, "string constants are not supported by Vili (M1 subset)");
        }
        Ok(SymKind::Const { ty: t, val })
    }

    fn check_storable(&self, t: Type, span: Span) -> PResult<()> {
        if t == Type::Cstring {
            return err(at(span), Category::Unsupported, "cstring variables are not supported by Vili (M1 subset)");
        }
        Ok(())
    }

    fn resolve_type(&mut self, e: &Expr) -> PResult<Type> {
        let ExprKind::Ident(name) = &e.kind else {
            return err(at(e.span), Category::Unsupported, "this type expression is not supported by Vili (M1 subset)");
        };
        let Some(s) = self.lookup(name) else {
            return err(at(e.span), Category::Undeclared, format!("Undeclared name: {name}"));
        };
        self.out.idents[e.id as usize] = Some(s);
        self.resolve_sym(s)?;
        match &self.out.syms[s].kind {
            SymKind::TypeName(t) => Ok(*t),
            SymKind::Unsupported => err(at(e.span), Category::Unsupported, format!("type '{name}' is not supported by Vili (M1 subset)")),
            _ => err(at(e.span), Category::TypeMismatch, format!("'{name}' is not a type")),
        }
    }

    fn proc_signature(&mut self, name: &Name, lit: &ProcLit, attrs: &[Attribute], decl: Option<usize>, foreign: bool) -> PResult<usize> {
        let cc = match &lit.cc {
            None => Cc::Odin,
            Some((s, _)) if s == "odin" => Cc::Odin,
            Some((s, _)) if s == "c" || s == "cdecl" => Cc::C,
            Some((s, sp)) => return err(at(*sp), Category::Unsupported, format!("calling convention {s:?} is not supported by Vili (M1 subset)")),
        };
        if foreign && cc != Cc::C {
            return err(at(lit.span), Category::Unsupported, "foreign procedures must use the \"c\" calling convention in Vili (M1 subset)");
        }
        let mut export = false;
        let mut link_name = None;
        for a in attrs {
            match a.name.name.as_str() {
                "export" if a.value.is_none() => export = true,
                "link_name" => match a.value.as_ref().map(|v| &v.kind) {
                    Some(ExprKind::Str(s)) => link_name = Some(String::from_utf8_lossy(s).into_owned()),
                    _ => return err(at(a.name.span), Category::Syntax, "link_name expects a string"),
                },
                other => return err(at(a.name.span), Category::Unsupported, format!("attribute '{other}' is not supported by Vili (M1 subset)")),
            }
        }
        if export && cc != Cc::C {
            return err(at(name.span), Category::Unsupported, "exported procedures must use the \"c\" calling convention in Vili (M1 subset)");
        }
        let mut params = Vec::new();
        let mut names = Vec::new();
        let mut c_vararg = false;
        for p in &lit.params {
            if p.c_vararg {
                if !matches!(&p.ty.kind, ExprKind::Ident(n) if n == "any") || cc != Cc::C {
                    return err(at(p.ty.span), Category::Unsupported, "#c_vararg is only supported as '..any' on \"c\" procedures");
                }
                c_vararg = true;
                continue;
            }
            let t = self.resolve_type(&p.ty)?;
            self.check_storable(t, p.ty.span).or_else(|e| if foreign { Ok(()) } else { Err(e) })?;
            params.push(t);
            names.push(p.name.name.clone());
        }
        let result = match &lit.result {
            Some(r) => {
                let t = self.resolve_type(r)?;
                if t == Type::Cstring && !foreign {
                    return err(at(r.span), Category::Unsupported, "cstring results are not supported by Vili (M1 subset)");
                }
                Some(t)
            }
            None => None,
        };
        if lit.diverging && !foreign {
            return err(at(lit.span), Category::Unsupported, "diverging ('-> !') Odin procedures are not supported by Vili (M1 subset)");
        }
        if c_vararg && cc != Cc::C {
            return err(at(lit.span), Category::Unsupported, "#c_vararg on non-\"c\" procedures");
        }
        let link = if foreign || export { link_name.unwrap_or_else(|| name.name.clone()) } else { link_name.unwrap_or_else(|| format!("main.{}", name.name)) };
        self.out.procs.push(ProcInfo {
            name: name.name.clone(),
            link_name: link,
            cc,
            params,
            param_names: names,
            param_syms: Vec::new(),
            result,
            diverging: lit.diverging,
            c_vararg,
            foreign,
            export,
            decl,
            span: name.span,
        });
        Ok(self.out.procs.len() - 1)
    }

    // ------------------------------------------------------------- statements

    fn check_body(&mut self, pid: usize, di: usize) -> PResult<()> {
        let file = self.file;
        let Decl::Proc { lit, .. } = &file.decls[di] else { unreachable!() };
        let body = lit.body.as_ref().unwrap();
        self.scopes.push(HashMap::new());
        let mut syms = Vec::new();
        let mut pi = 0;
        for p in &lit.params {
            if p.c_vararg {
                continue;
            }
            let ty = self.out.procs[pid].params[pi];
            pi += 1;
            let s = self.declare(&p.name, SymKind::Var { ty, storage: Storage::Local, mutable: false, is_param: true })?;
            self.out.decl_syms.insert(p.name.span.lo, s);
            syms.push(s);
        }
        self.out.procs[pid].param_syms = syms;
        self.cur_result = self.out.procs[pid].result;
        // The body is a new scope nested inside the parameter scope
        // (the official compiler accepts `proc(x: int) { x := 2 }`).
        self.block(&body.stmts)?;
        self.scopes.pop();
        if self.cur_result.is_some() && !self.block_terminates(&body.stmts) {
            let close = Span::new(body.span.hi as usize - 1, body.span.hi as usize);
            return err(close, Category::MissingReturn, format!("Missing return statement at the end of the procedure '{}'", self.out.procs[pid].name));
        }
        self.cur_result = None;
        Ok(())
    }

    fn block(&mut self, stmts: &[Stmt]) -> PResult<()> {
        self.scopes.push(HashMap::new());
        for s in stmts {
            self.stmt(s)?;
        }
        self.scopes.pop();
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt) -> PResult<()> {
        match &s.kind {
            StmtKind::Expr(e) => {
                let is_call = matches!(&strip_parens(e).kind, ExprKind::Call { .. });
                let op = self.expr(e, None)?;
                let is_conversion = matches!(self.out.calls[strip_parens(e).id as usize], Some(CallTarget::Convert(_)));
                if !is_call || is_conversion {
                    return err(at(e.span), Category::InvalidOp, "Expression is not used");
                }
                let _ = op;
                Ok(())
            }
            StmtKind::Var { names, ty, values } => {
                let declared = match ty {
                    Some(t) => Some(self.resolve_type(t)?),
                    None => None,
                };
                if !values.is_empty() && values.len() != names.len() {
                    return err(at(names[0].span), Category::ArgCount, format!("Assignment count mismatch '{}' = '{}'", names.len(), values.len()));
                }
                let mut tys = Vec::new();
                for (i, _) in names.iter().enumerate() {
                    let t = if let Some(v) = values.get(i) {
                        let op = self.expr(v, declared)?;
                        let t = match declared {
                            Some(t) => t,
                            None => self.default_type_of(v, &op)?,
                        };
                        self.convert(v, &op, t, "variable declaration")?;
                        t
                    } else {
                        declared.unwrap()
                    };
                    tys.push(t);
                }
                for (nm, t) in names.iter().zip(tys) {
                    self.check_storable(t, nm.span)?;
                    let sid = self.declare(nm, SymKind::Var { ty: t, storage: Storage::Local, mutable: true, is_param: false })?;
                    self.out.decl_syms.insert(nm.span.lo, sid);
                }
                Ok(())
            }
            StmtKind::Const { names, ty, values } => {
                if names.len() != 1 || values.len() != 1 {
                    return err(at(s.span), Category::Unsupported, "multiple constant declarations are not supported by Vili (M1 subset)");
                }
                let kind = self.const_decl(ty.as_ref(), &values[0])?;
                let sid = self.declare(&names[0], kind)?;
                self.out.decl_syms.insert(names[0].span.lo, sid);
                Ok(())
            }
            StmtKind::Assign { lhs, op, op_span, rhs } => self.assign(lhs, *op, *op_span, rhs),
            StmtKind::If { init, cond, then_, else_ } => {
                self.scopes.push(HashMap::new());
                if let Some(i) = init {
                    self.simple_init(i)?;
                }
                self.condition(cond, "if")?;
                self.block(&then_.stmts)?;
                if let Some(e) = else_ {
                    self.stmt(e)?;
                }
                self.scopes.pop();
                Ok(())
            }
            StmtKind::For { label, init, cond, post, body } => {
                self.scopes.push(HashMap::new());
                if let Some(i) = init {
                    self.simple_init(i)?;
                }
                if let Some(c) = cond {
                    self.condition(c, "for")?;
                }
                if let Some(p) = post {
                    if matches!(p.kind, StmtKind::Var { .. } | StmtKind::Const { .. }) {
                        return err(at(p.span), Category::Syntax, "Cannot declare variables in the post statement of a 'for' loop");
                    }
                    self.stmt(p)?;
                }
                self.breakables.push(Breakable { label: label.as_ref().map(|l| l.name.clone()), kind: BreakKind::Loop });
                let r = self.block(&body.stmts);
                self.breakables.pop();
                self.scopes.pop();
                r
            }
            StmtKind::ForRange { label, var, lo, hi, inclusive, body } => {
                let lop = self.expr(lo, None)?;
                let hop = self.expr(hi, None)?;
                let t = self.unify(lo, &lop, hi, &hop, at(lo.span))?;
                let t = if t.is_untyped() { t.default_type() } else { t };
                if !matches!(t, Type::Int(_)) {
                    return err(at(lo.span), Category::Unsupported, "only integer ranges are supported by Vili (M1 subset)");
                }
                self.convert(lo, &lop, t, "range")?;
                self.convert(hi, &hop, t, "range")?;
                if let (Some(ConstVal::Int(a)), Some(ConstVal::Int(b))) = (&self.out.consts[lo.id as usize], &self.out.consts[hi.id as usize]) {
                    let ok = if *inclusive { a <= b } else { a < b };
                    if !ok {
                        return err(at(lo.span.to(hi.span)), Category::InvalidOp, "Invalid interval range");
                    }
                }
                self.scopes.push(HashMap::new());
                if let Some(v) = var {
                    let sid = self.declare(v, SymKind::Var { ty: t, storage: Storage::Local, mutable: false, is_param: false })?;
                    self.out.decl_syms.insert(v.span.lo, sid);
                }
                self.breakables.push(Breakable { label: label.as_ref().map(|l| l.name.clone()), kind: BreakKind::Loop });
                let r = self.block(&body.stmts);
                self.breakables.pop();
                self.scopes.pop();
                r
            }
            StmtKind::Switch { label, init, tag, clauses } => {
                self.scopes.push(HashMap::new());
                if let Some(i) = init {
                    self.simple_init(i)?;
                }
                let tag_ty = match tag {
                    Some(t) => {
                        let op = self.expr(t, None)?;
                        let ty = self.default_type_of(t, &op)?;
                        self.convert(t, &op, ty, "switch")?;
                        if !(matches!(ty, Type::Int(_) | Type::F32 | Type::F64 | Type::Bool)) {
                            return err(at(t.span), Category::Unsupported, "switch on this type is not supported by Vili (M1 subset)");
                        }
                        Some(ty)
                    }
                    None => None,
                };
                let mut defaults = 0;
                let mut seen: Vec<BigInt> = Vec::new();
                for cl in clauses {
                    if cl.items.is_empty() {
                        defaults += 1;
                        if defaults > 1 {
                            return err(at(cl.span), Category::InvalidOp, "Multiple default cases in a switch statement");
                        }
                    }
                    for item in &cl.items {
                        match (item, tag_ty) {
                            (CaseItem::Single(e), Some(t)) => {
                                let op = self.expr(e, Some(t))?;
                                self.convert(e, &op, t, "case")?;
                                if let Some(ConstVal::Int(v)) = &self.out.consts[e.id as usize] {
                                    if seen.contains(v) {
                                        return err(at(e.span), Category::InvalidOp, format!("Duplicate case '{}'", v.to_decimal()));
                                    }
                                    seen.push(v.clone());
                                }
                            }
                            (CaseItem::Single(e), None) => {
                                self.condition(e, "case")?;
                            }
                            (CaseItem::Range { lo, hi, .. }, Some(t)) => {
                                if !matches!(t, Type::Int(_) | Type::F32 | Type::F64) {
                                    return err(at(lo.span), Category::InvalidOp, "Ranges are only allowed for numeric switch tags");
                                }
                                for e in [lo, hi] {
                                    let op = self.expr(e, Some(t))?;
                                    self.convert(e, &op, t, "case")?;
                                }
                            }
                            (CaseItem::Range { lo, .. }, None) => {
                                return err(at(lo.span), Category::InvalidOp, "Ranges require a switch tag");
                            }
                        }
                    }
                }
                self.breakables.push(Breakable { label: label.as_ref().map(|l| l.name.clone()), kind: BreakKind::Switch });
                for cl in clauses {
                    self.scopes.push(HashMap::new());
                    for (si, st) in cl.body.iter().enumerate() {
                        // Upstream accepts `fallthrough` even in the last clause (it then exits the switch).
                        if matches!(st.kind, StmtKind::Fallthrough) && si + 1 == cl.body.len() {
                            continue;
                        }
                        self.stmt(st)?;
                    }
                    self.scopes.pop();
                }
                self.breakables.pop();
                self.scopes.pop();
                Ok(())
            }
            StmtKind::Return(v) => match (v, self.cur_result) {
                (None, None) => Ok(()),
                (Some(e), None) => err(at(e.span), Category::ArgCount, "No return values expected"),
                (None, Some(_)) => err(at(s.span), Category::ArgCount, "Expected 1 return value, got 0"),
                (Some(e), Some(t)) => {
                    let op = self.expr(e, Some(t))?;
                    self.convert(e, &op, t, "return statement")
                }
            },
            StmtKind::Break(label) | StmtKind::Continue(label) => {
                let is_break = matches!(s.kind, StmtKind::Break(_));
                match label {
                    Some(l) => match self.breakables.iter().rev().find(|b| b.label.as_deref() == Some(&l.name)) {
                        None => err(at(l.span), Category::Undeclared, format!("Undeclared name: {}", l.name)),
                        Some(b) if !is_break && b.kind == BreakKind::Block => {
                            err(at(l.span), Category::Branch, format!("Label '{}' can only be used with 'break'", l.name))
                        }
                        Some(b) if !is_break && b.kind != BreakKind::Loop => err(at(s.span), Category::Branch, "'continue' only allowed in non-inline loops"),
                        _ => Ok(()),
                    },
                    None => {
                        if is_break && !self.breakables.iter().any(|b| b.kind != BreakKind::Block) {
                            err(at(s.span), Category::Branch, "'break' only allowed in non-inline loops or 'switch' statements")
                        } else if !is_break && !self.breakables.iter().any(|b| b.kind == BreakKind::Loop) {
                            err(at(s.span), Category::Branch, "'continue' only allowed in non-inline loops")
                        } else {
                            Ok(())
                        }
                    }
                }
            }
            StmtKind::Fallthrough => err(at(s.span), Category::Branch, "'fallthrough' statement in illegal position, expected at the end of a 'case' block"),
            StmtKind::Block(b) => self.block(&b.stmts),
            StmtKind::Labeled { label, stmt } => {
                self.breakables.push(Breakable { label: Some(label.name.clone()), kind: BreakKind::Block });
                let r = self.stmt(stmt);
                self.breakables.pop();
                r
            }
        }
    }

    fn simple_init(&mut self, s: &Stmt) -> PResult<()> {
        match s.kind {
            StmtKind::Var { .. } | StmtKind::Assign { .. } | StmtKind::Expr(_) | StmtKind::Const { .. } => self.stmt(s),
            _ => err(at(s.span), Category::Syntax, "Expected a simple statement"),
        }
    }

    fn condition(&mut self, e: &Expr, what: &str) -> PResult<()> {
        let op = self.expr(e, Some(Type::Bool))?;
        if op.ty == Type::Invalid {
            return Ok(());
        }
        if !op.ty.is_boolean() || !matches!(op.kind, OpKind::Value) {
            return err(at(e.span), Category::TypeMismatch, format!("Non-boolean condition in '{what}' statement"));
        }
        self.convert(e, &op, Type::Bool, what)
    }

    fn assign(&mut self, lhs: &[Expr], op: Option<BinaryOp>, op_span: Span, rhs: &[Expr]) -> PResult<()> {
        if lhs.len() != rhs.len() {
            return err(at(lhs[0].span), Category::ArgCount, format!("Assignment count mismatch '{}' = '{}'", lhs.len(), rhs.len()));
        }
        if op.is_some() && lhs.len() != 1 {
            return err(at(op_span), Category::Syntax, "Compound assignment requires exactly one operand on each side");
        }
        // Targets first (to resolve them), then values.
        let mut targets: Vec<Option<Type>> = Vec::new();
        for l in lhs {
            let l = strip_parens(l);
            match &l.kind {
                ExprKind::Ident(n) if n == "_" => {
                    if op.is_some() {
                        return err(at(l.span), Category::NotAssignable, "Cannot assign to '_' with a compound operator");
                    }
                    targets.push(None);
                }
                ExprKind::Ident(n) => {
                    let Some(s) = self.lookup(n) else {
                        return err(at(l.span), Category::Undeclared, format!("Undeclared name: {n}"));
                    };
                    self.resolve_sym(s)?;
                    self.out.idents[l.id as usize] = Some(s);
                    match &self.out.syms[s].kind {
                        SymKind::Var { ty, mutable: true, .. } => {
                            self.out.types[l.id as usize] = *ty;
                            targets.push(Some(*ty));
                        }
                        SymKind::Var { is_param: true, .. } => {
                            return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{n}' which is a procedure parameter"));
                        }
                        SymKind::Unsupported => return err(at(l.span), Category::Unsupported, format!("'{n}' is not supported by Vili (M1 subset)")),
                        _ => return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{n}'")),
                    }
                }
                ExprKind::Call { .. } | ExprKind::Binary { .. } | ExprKind::Unary { .. } | ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::HexFloat(_) => {
                    return err(at(l.span), Category::NotAssignable, "Cannot assign to this expression");
                }
                _ => return err(at(l.span), Category::Unsupported, "this assignment target is not supported by Vili (M1 subset)"),
            }
        }
        for (r, t) in rhs.iter().zip(targets) {
            match (op, t) {
                (None, None) => {
                    let o = self.expr(r, None)?;
                    if matches!(o.kind, OpKind::NoValue) {
                        return err(at(r.span), Category::TypeMismatch, "Expression does not produce a value");
                    }
                    let dt = self.default_type_of(r, &o)?;
                    self.convert(r, &o, dt, "assignment")?;
                }
                (None, Some(t)) => {
                    let o = self.expr(r, Some(t))?;
                    self.convert(r, &o, t, "assignment")?;
                }
                (Some(bop), Some(t)) => {
                    let lop = Operand::value(t, None);
                    let res = self.binary_typed(bop, op_span, &lhs[0], lop, r, Some(t))?;
                    if res.ty != t && res.ty != Type::Invalid {
                        return err(at(r.span), Category::TypeMismatch, format!("Cannot assign value of type '{}' to '{}'", res.ty.name(), t.name()));
                    }
                }
                (Some(_), None) => unreachable!(),
            }
        }
        Ok(())
    }

    fn block_terminates(&self, stmts: &[Stmt]) -> bool {
        stmts.last().is_some_and(|s| self.terminates(s))
    }

    fn terminates(&self, s: &Stmt) -> bool {
        match &s.kind {
            StmtKind::Return(_) => true,
            StmtKind::Expr(e) => match self.out.calls[strip_parens(e).id as usize] {
                Some(CallTarget::Proc(p)) => self.out.procs[p].diverging,
                _ => false,
            },
            StmtKind::Block(b) => self.block_terminates(&b.stmts),
            StmtKind::Labeled { label, stmt } => self.terminates(stmt) && !has_break(std::slice::from_ref(stmt.as_ref()), Some(label.name.as_str()), false),
            StmtKind::If { then_, else_: Some(e), .. } => self.block_terminates(&then_.stmts) && self.terminates(e),
            StmtKind::For { cond: None, label, body, .. } => !has_break(&body.stmts, label.as_ref().map(|l| l.name.as_str()), true),
            StmtKind::Switch { label, clauses, .. } => {
                clauses.iter().any(|c| c.items.is_empty())
                    && clauses.iter().all(|c| {
                        !has_break(&c.body, label.as_ref().map(|l| l.name.as_str()), true)
                            && (matches!(c.body.last().map(|s| &s.kind), Some(StmtKind::Fallthrough)) || self.block_terminates(&c.body))
                    })
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------- expressions

    fn record(&mut self, e: &Expr, op: &Operand) {
        self.out.types[e.id as usize] = op.ty;
        self.out.consts[e.id as usize] = op.val.clone();
    }

    /// Type a variable takes from an initializer when no type is written.
    fn default_type_of(&self, e: &Expr, op: &Operand) -> PResult<Type> {
        match op.kind {
            OpKind::Value => {}
            OpKind::NoValue => return err(at(e.span), Category::TypeMismatch, "Expression does not produce a value"),
            OpKind::TypeExpr(_) => return err(at(e.span), Category::TypeMismatch, "A type is not an expression"),
            OpKind::ProcRef => return err(at(e.span), Category::Unsupported, "procedure values are not supported by Vili (M1 subset)"),
        }
        if op.ty == Type::UntypedString {
            return err(at(e.span), Category::Unsupported, "string values are not supported by Vili (M1 subset)");
        }
        Ok(op.ty.default_type())
    }

    /// Convert an operand to `target` (assignment semantics), recording the final type.
    fn convert(&mut self, e: &Expr, op: &Operand, target: Type, context: &str) -> PResult<()> {
        if op.ty == Type::Invalid || target == Type::Invalid {
            return Ok(());
        }
        match op.kind {
            OpKind::Value => {}
            _ => {
                self.default_type_of(e, op)?;
            }
        }
        if op.ty.is_untyped() && op.val.is_none() {
            // An untyped non-constant shift such as `1 << n` takes its type from context.
            return self.retype(e, target);
        }
        if op.ty.is_untyped() {
            let val = op.val.clone().expect("untyped operands are constant");
            let converted = self.represent(e, &val, op.ty, target, false)?;
            self.set_final(e, target, Some(converted));
            return Ok(());
        }
        if op.ty != target {
            let what = expr_text(e);
            return err(
                at(e.span),
                Category::TypeMismatch,
                format!("Cannot assign value '{what}' of type '{}' to '{}' in a {context}", op.ty.name(), target.name()),
            );
        }
        self.set_final(e, target, op.val.clone());
        Ok(())
    }

    fn set_final(&mut self, e: &Expr, t: Type, v: Option<ConstVal>) {
        let mut cur = e;
        loop {
            self.out.types[cur.id as usize] = t;
            if v.is_some() {
                self.out.consts[cur.id as usize] = v.clone();
            }
            match &cur.kind {
                ExprKind::Paren(inner) => cur = inner,
                _ => break,
            }
        }
    }

    /// Representability of a constant in a target type (untyped conversion or explicit cast).
    fn represent(&self, e: &Expr, v: &ConstVal, from: Type, to: Type, cast: bool) -> PResult<ConstVal> {
        let fail_cat = |cat: Category, msg: String| -> PResult<ConstVal> { err(at(e.span), cat, msg) };
        let desc = v.describe();
        let cannot = |kind: &str| {
            if cast {
                format!("Cannot cast '{desc}' as '{}' from '{}'", to.name(), from.name())
            } else {
                format!("Cannot {kind} numeric value '{desc}' to '{}' from '{}'", to.name(), from.name())
            }
        };
        // Giving a constant a float type, exactly as upstream `check_representable_as_constant`
        // (dev-2026-12) does:
        // * an exact rational is rounded once, directly to the target format;
        // * an integer is rounded to f64 and then, for f32, rounded again (upstream's
        //   `check_update_float_precision`), which can differ from one rounding at halfway points;
        // * an already-rounded f64 value is narrowed with one rounding.
        // Overflow to infinity is an error only for exact (integer or rational) sources.
        let to_float = |t: Type| -> PResult<ConstVal> {
            let (r, exact) = match v {
                ConstVal::Float(FVal::Exact(q)) => (if t == Type::F32 { q.to_f32() as f64 } else { q.to_f64() }, true),
                ConstVal::Int(i) => (if t == Type::F32 { i.to_f64() as f32 as f64 } else { i.to_f64() }, true),
                ConstVal::Float(FVal::F64(f)) => (if t == Type::F32 { *f as f32 as f64 } else { *f }, false),
                _ => unreachable!("only numeric constants reach float conversion"),
            };
            if exact && r.is_infinite() {
                return fail_cat(Category::ConstOverflow, cannot("convert"));
            }
            Ok(ConstVal::Float(FVal::F64(r)))
        };
        match (v, to) {
            (ConstVal::Int(i), Type::Int(t)) => {
                if !t.contains(i) {
                    return fail_cat(Category::ConstOverflow, cannot("convert"));
                }
                Ok(ConstVal::Int(i.clone()))
            }
            (ConstVal::Float(f), Type::Int(t)) => match f.as_integer() {
                Some(i) if t.contains(&i) => Ok(ConstVal::Int(i)),
                _ => fail_cat(Category::ConstOverflow, cannot("convert")),
            },
            (ConstVal::Bool(b), Type::Int(_)) if cast => Ok(ConstVal::Int(BigInt::from_i128(*b as i128))),
            (ConstVal::Int(_) | ConstVal::Float(_), Type::F32 | Type::F64) => to_float(to),
            (ConstVal::Bool(b), Type::Bool) => Ok(ConstVal::Bool(*b)),
            (ConstVal::Str(s), Type::Cstring) => Ok(ConstVal::Str(s.clone())),
            _ => fail_cat(
                Category::TypeMismatch,
                if cast {
                    format!("Cannot cast '{desc}' as '{}' from '{}'", to.name(), from.name())
                } else {
                    format!("Cannot convert '{desc}' to '{}' from '{}'", to.name(), from.name())
                },
            ),
        }
    }

    fn expr(&mut self, e: &Expr, hint: Option<Type>) -> PResult<Operand> {
        let op = self.expr_inner(e, hint)?;
        self.record(e, &op);
        Ok(op)
    }

    fn expr_inner(&mut self, e: &Expr, hint: Option<Type>) -> PResult<Operand> {
        match &e.kind {
            ExprKind::Int(v) => Ok(Operand::value(Type::UntypedInt, Some(ConstVal::Int(v.clone())))),
            ExprKind::Float(text) => {
                let Some(r) = Rat::from_decimal(text) else {
                    // Upstream rejects |decimal exponent| > 65536 in the tokenizer/parser.
                    return err(at(e.span), Category::Syntax, "Invalid float literal");
                };
                if !text.contains('.') && !text.contains('-') {
                    // Upstream: a literal such as `1e3` is an untyped integer.
                    return Ok(Operand::value(Type::UntypedInt, Some(ConstVal::Int(r.trunc()))));
                }
                let v = if r.is_zero() { FVal::F64(0.0) } else { FVal::Exact(r) };
                Ok(Operand::value(Type::UntypedFloat, Some(ConstVal::Float(v))))
            }
            ExprKind::HexFloat(bits) => Ok(Operand::value(Type::UntypedFloat, Some(ConstVal::Float(FVal::F64(f64::from_bits(*bits)))))),
            ExprKind::Rune(r) => Ok(Operand::value(Type::UntypedRune, Some(ConstVal::Int(BigInt::from_i128(*r as i128))))),
            ExprKind::Str(s) => Ok(Operand::value(Type::UntypedString, Some(ConstVal::Str(Rc::from(s.as_slice()))))),
            ExprKind::Paren(inner) => self.expr(inner, hint),
            ExprKind::Ident(name) => {
                if name == "_" {
                    return err(at(e.span), Category::InvalidOp, "'_' cannot be used as a value");
                }
                let Some(s) = self.lookup(name) else {
                    return err(at(e.span), Category::Undeclared, format!("Undeclared name: {name}"));
                };
                self.resolve_sym(s)?;
                self.out.idents[e.id as usize] = Some(s);
                match &self.out.syms[s].kind {
                    SymKind::Const { ty, val } => Ok(Operand::value(*ty, Some(val.clone()))),
                    SymKind::Var { ty, .. } => Ok(Operand::value(*ty, None)),
                    SymKind::TypeName(t) => Ok(Operand { ty: *t, val: None, kind: OpKind::TypeExpr(*t) }),
                    SymKind::Proc(_) => Ok(Operand { ty: Type::Invalid, val: None, kind: OpKind::ProcRef }),
                    SymKind::ForeignLib(_) => err(at(e.span), Category::TypeMismatch, format!("'{name}' is a foreign library, not a value")),
                    SymKind::Unsupported => err(at(e.span), Category::Unsupported, format!("'{name}' is not supported by Vili (M1 subset)")),
                    SymKind::Pending(_) | SymKind::InProgress => err(at(e.span), Category::InvalidOp, format!("Cyclic reference to '{name}'")),
                }
            }
            ExprKind::Unary { op, x } => self.unary(e, *op, x, hint),
            ExprKind::Binary { op, op_span, l, r } => {
                if op.is_logical() {
                    let lo = self.expr(l, Some(Type::Bool))?;
                    let ro = self.expr(r, Some(Type::Bool))?;
                    for (x, o) in [(l, &lo), (r, &ro)] {
                        self.expect_value(x, o)?;
                        if !o.ty.is_boolean() {
                            return err(at(*op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with boolean expressions", op.symbol()));
                        }
                    }
                    let (Some(ConstVal::Bool(a)), Some(ConstVal::Bool(b))) = (&lo.val, &ro.val) else {
                        self.convert(l, &lo, Type::Bool, "operand")?;
                        self.convert(r, &ro, Type::Bool, "operand")?;
                        return Ok(Operand::value(Type::Bool, None));
                    };
                    let v = if *op == BinaryOp::CmpAnd { *a && *b } else { *a || *b };
                    let ty = if lo.ty == Type::Bool || ro.ty == Type::Bool { Type::Bool } else { Type::UntypedBool };
                    return Ok(Operand::value(ty, Some(ConstVal::Bool(v))));
                }
                let hint = hint.filter(|_| !op.is_comparison());
                let lo = self.expr(l, hint)?;
                self.binary_typed(*op, *op_span, l, lo, r, hint)
            }
            ExprKind::Ternary { cond, then_, else_ } => {
                self.condition(cond, "ternary")?;
                let a = self.expr(then_, hint)?;
                let b = self.expr(else_, hint)?;
                self.expect_value(then_, &a)?;
                self.expect_value(else_, &b)?;
                let mut t = self.unify(then_, &a, else_, &b, at(then_.span))?;
                if t.is_untyped() {
                    let cond_const = self.out.consts[cond.id as usize].clone();
                    if let (Some(ConstVal::Bool(c)), Some(av), Some(bv)) = (cond_const, a.val.clone(), b.val.clone()) {
                        let (av, bv) = (self.coerce_untyped(&av, a.ty, t), self.coerce_untyped(&bv, b.ty, t));
                        return Ok(Operand::value(t, Some(if c { av } else { bv })));
                    }
                    t = match hint {
                        Some(h) if !h.is_untyped() => h,
                        _ => t.default_type(),
                    };
                    if t == Type::UntypedString {
                        return err(at(e.span), Category::Unsupported, "string values are not supported by Vili (M1 subset)");
                    }
                }
                self.convert(then_, &a, t, "ternary expression")?;
                self.convert(else_, &b, t, "ternary expression")?;
                Ok(Operand::value(t, None))
            }
            ExprKind::Cast { ty, x } => {
                let t = self.resolve_type(ty)?;
                self.conversion(e, t, x)
            }
            ExprKind::Call { callee, args } => self.call(e, callee, args),
        }
    }

    fn expect_value(&self, e: &Expr, op: &Operand) -> PResult<()> {
        match op.kind {
            OpKind::Value => Ok(()),
            OpKind::NoValue => err(at(e.span), Category::TypeMismatch, format!("'{}' used as a value but it does not return one", expr_text(e))),
            OpKind::TypeExpr(_) => err(at(e.span), Category::TypeMismatch, format!("'{}' is a type, not an expression", expr_text(e))),
            OpKind::ProcRef => err(at(e.span), Category::Unsupported, "procedure values are not supported by Vili (M1 subset)"),
        }
    }

    fn coerce_untyped(&self, v: &ConstVal, from: Type, to: Type) -> ConstVal {
        match (v, from, to) {
            (ConstVal::Int(i), _, Type::UntypedFloat) => ConstVal::Float(FVal::from_int(i)),
            _ => v.clone(),
        }
    }

    /// Common type of two operands for a binary operation (Odin's untyped rules).
    fn unify(&mut self, l: &Expr, lo: &Operand, r: &Expr, ro: &Operand, op_pos: Span) -> PResult<Type> {
        let (lt, rt) = (lo.ty, ro.ty);
        if lt == Type::Invalid || rt == Type::Invalid {
            return Ok(Type::Invalid);
        }
        match (lt.is_untyped(), rt.is_untyped()) {
            (true, true) => {
                if lt == rt {
                    return Ok(lt);
                }
                if lt.untyped_rank() > 0 && rt.untyped_rank() > 0 {
                    return Ok(if lt.untyped_rank() >= rt.untyped_rank() { lt } else { rt });
                }
                err(op_pos, Category::TypeMismatch, format!("Mismatched types '{}' vs '{}'", lt.name(), rt.name()))
            }
            (true, false) => {
                self.convert(l, lo, rt, "binary expression")?;
                Ok(rt)
            }
            (false, true) => {
                self.convert(r, ro, lt, "binary expression")?;
                Ok(lt)
            }
            (false, false) => {
                if lt != rt {
                    return err(
                        op_pos,
                        Category::TypeMismatch,
                        format!("Mismatched types in binary expression '{} ? {}' : '{}' vs '{}'", expr_text(l), expr_text(r), lt.name(), rt.name()),
                    );
                }
                Ok(lt)
            }
        }
    }

    /// Typing and folding of a non-logical binary operation with an already-checked lhs.
    fn binary_typed(&mut self, op: BinaryOp, op_span: Span, l: &Expr, lo: Operand, r: &Expr, hint: Option<Type>) -> PResult<Operand> {
        self.expect_value(l, &lo)?;
        if matches!(op, BinaryOp::Shl | BinaryOp::Shr) {
            return self.shift(op, op_span, l, lo, r, hint);
        }
        let ro = self.expr(r, if lo.ty.is_untyped() || op.is_comparison() { None } else { Some(lo.ty) })?;
        self.expect_value(r, &ro)?;
        let t = self.unify(l, &lo, r, &ro, at(op_span))?;
        if t == Type::Invalid {
            return Ok(Operand::invalid());
        }
        let lv = self.out.consts[l.id as usize].clone().or(lo.val.clone());
        let rv = self.out.consts[r.id as usize].clone().or(ro.val.clone());
        let lv = lv.map(|v| self.coerce_untyped(&v, lo.ty, t));
        let rv = rv.map(|v| self.coerce_untyped(&v, ro.ty, t));
        if op.is_comparison() {
            let ordered = !matches!(op, BinaryOp::Eq | BinaryOp::NotEq);
            let ok = if ordered { t.is_numeric() } else { t.is_numeric() || t.is_boolean() };
            if !ok {
                let lt = lo.ty.default_type();
                return err(
                    at(l.span),
                    if matches!(t, Type::Cstring | Type::UntypedString) { Category::Unsupported } else { Category::InvalidOp },
                    format!("Cannot compare expression. Operator '{}' not defined between the types '{}' and '{}'.", op.symbol(), lt.name(), lt.name()),
                );
            }
            if t.is_untyped() && (lv.is_none() || rv.is_none()) {
                let dt = t.default_type();
                self.convert(l, &lo, dt, "comparison")?;
                self.convert(r, &ro, dt, "comparison")?;
                return Ok(Operand::value(Type::Bool, None));
            }
            let res_ty = if lo.ty.is_untyped() && ro.ty.is_untyped() { Type::UntypedBool } else { Type::Bool };
            if let (Some(a), Some(b)) = (&lv, &rv) {
                return Ok(Operand::value(res_ty, Some(ConstVal::Bool(fold_compare(op, a, b)))));
            }
            return Ok(Operand::value(Type::Bool, None));
        }
        // Arithmetic / bitwise.
        match op {
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Quo => {
                if !t.is_numeric() {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with numeric expressions", op.symbol()));
                }
            }
            BinaryOp::Mod | BinaryOp::ModMod => {
                if !t.is_integer() {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with integers", op.symbol()));
                }
            }
            BinaryOp::And | BinaryOp::Or | BinaryOp::Xor | BinaryOp::AndNot => {
                if !(t.is_integer() || t.is_boolean()) {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with integers or booleans", op.symbol()));
                }
            }
            _ => unreachable!(),
        }
        // Upstream (check_expr.cpp, check_binary_expr) rejects a constant zero divisor only
        // when the dividend is constant or of integer type: a runtime float divided by a
        // constant zero is allowed (IEEE infinity or NaN).
        if matches!(op, BinaryOp::Quo | BinaryOp::Mod | BinaryOp::ModMod) && (lv.is_some() || t.is_integer()) {
            let zero = match &rv {
                Some(ConstVal::Int(i)) => i.is_zero(),
                Some(ConstVal::Float(f)) => f.is_zero(),
                _ => false,
            };
            if zero {
                let msg = if op == BinaryOp::Quo {
                    "Division by zero not allowed".to_string()
                } else {
                    format!("Division by zero through '{}' not allowed", op.symbol())
                };
                return err(at(r.span), Category::DivByZeroConst, msg);
            }
        }
        if let (Some(a), Some(b)) = (lv, rv) {
            let v = fold_arith(op, &a, &b, t).map_err(|m| Diag::new(at(l.span), Category::Unsupported, m))?;
            let v = self.check_typed_const(l, op, r, v, t)?;
            return Ok(Operand::value(t, Some(v)));
        }
        Ok(Operand::value(t, None))
    }

    /// Typed constant results must be representable (Odin does not wrap constants).
    fn check_typed_const(&self, l: &Expr, op: BinaryOp, r: &Expr, v: ConstVal, t: Type) -> PResult<ConstVal> {
        match (&v, t) {
            (ConstVal::Int(i), Type::Int(it)) if !it.contains(i) => err(
                at(l.span),
                Category::ConstOverflow,
                format!("Numeric value '{}' from '{} {} {}' cannot be represented by '{}'", i.to_decimal(), expr_text(l), op.symbol(), expr_text(r), it.name()),
            ),
            (ConstVal::Float(f), Type::F32) => Ok(ConstVal::Float(FVal::F64(f.to_f32() as f64))),
            (ConstVal::Float(f), Type::F64) => Ok(ConstVal::Float(FVal::F64(f.to_f64()))),
            _ => Ok(v),
        }
    }

    fn shift(&mut self, op: BinaryOp, op_span: Span, l: &Expr, lo: Operand, r: &Expr, hint: Option<Type>) -> PResult<Operand> {
        let ro = self.expr(r, None)?;
        self.expect_value(r, &ro)?;
        // The amount must be an unsigned integer or a non-negative integer constant.
        let amount_const: Option<BigInt> = match (&ro.ty, &ro.val) {
            (t, Some(ConstVal::Int(v))) if t.is_untyped() && !v.is_neg() => Some(v.clone()),
            (t, Some(ConstVal::Float(f))) if t.is_untyped() && f.as_integer().is_some_and(|i| !i.is_neg()) => f.as_integer(),
            (Type::Int(it), v) if !it.signed() => match v {
                Some(ConstVal::Int(v)) => Some(v.clone()),
                _ => None,
            },
            _ => {
                return err(at(r.span), Category::ShiftSigned, format!("Shift amount '{}' must be an unsigned integer", expr_text(r)));
            }
        };
        if ro.ty.is_untyped() {
            self.set_final(r, Type::Int(IntTy::Uint), amount_const.clone().map(ConstVal::Int));
        }
        let lt = lo.ty;
        let float_whole = matches!(&lo.val, Some(ConstVal::Float(f)) if f.as_integer().is_some());
        if !(lt.is_integer() || (lt == Type::UntypedFloat && float_whole)) {
            return err(at(op_span), Category::InvalidOp, format!("Shifted operand '{}' must be an integer", expr_text(l)));
        }
        let lv = match &lo.val {
            Some(ConstVal::Float(f)) => f.as_integer().map(ConstVal::Int),
            v => v.clone(),
        };
        let lt = if lt == Type::UntypedFloat { Type::UntypedInt } else { lt };
        if let (Some(ConstVal::Int(a)), Some(n)) = (&lv, amount_const) {
            // Exact arithmetic; typed results are then checked for representability.
            const MAX_SHIFT: u64 = 1 << 16;
            let n = n.to_i128().map_or(u64::MAX, |n| n as u64);
            let v = if op == BinaryOp::Shl {
                if a.is_zero() {
                    BigInt::zero()
                } else if n > MAX_SHIFT {
                    return err(at(l.span), Category::Unsupported, "constant shifts this large are not supported by Vili (M1 subset)");
                } else {
                    a.shl(n)
                }
            } else {
                a.shr(n.min(MAX_SHIFT * 2))
            };
            let v = self.check_typed_const(l, op, r, ConstVal::Int(v), lt)?;
            return Ok(Operand::value(lt, Some(v)));
        }
        // Non-constant shift of an untyped operand: the operand takes the type the context
        // gives the whole expression; without one the decision is delayed (`retype`).
        if lt.is_untyped() {
            if let Some(h) = hint.filter(|h| !h.is_untyped()) {
                return self.shift_retyped(l, &lo, h).map(|_| Operand::value(h, None));
            }
            return Ok(Operand::value(Type::UntypedInt, None));
        }
        Ok(Operand::value(lt, None))
    }

    /// Give the untyped left operand of a non-constant shift the type `t`.
    fn shift_retyped(&mut self, l: &Expr, lo: &Operand, t: Type) -> PResult<()> {
        if !matches!(t, Type::Int(_)) {
            return err(at(l.span), Category::TypeMismatch, format!("Shifted operand '{}' cannot convert to non-integer type '{}'", expr_text(l), t.name()));
        }
        self.convert(l, lo, t, "shift")
    }

    /// Resolve an untyped non-constant expression (rooted in shifts of untyped constants)
    /// to the type `t` required by its context.
    fn retype(&mut self, e: &Expr, t: Type) -> PResult<()> {
        let operand = |s: &Self, x: &Expr| Operand::value(s.out.types[x.id as usize], s.out.consts[x.id as usize].clone());
        match &e.kind {
            ExprKind::Paren(x) => self.retype(x, t)?,
            ExprKind::Binary { op: BinaryOp::Shl | BinaryOp::Shr, l, .. } => {
                let lo = operand(self, l);
                self.shift_retyped(l, &lo, t)?;
            }
            ExprKind::Binary { l, r, op, .. } if !op.is_comparison() && !op.is_logical() => {
                for x in [l, r] {
                    let o = operand(self, x);
                    if o.ty.is_untyped() {
                        self.convert(x, &o, t, "binary expression")?;
                    }
                }
            }
            ExprKind::Unary { x, .. } => {
                let o = operand(self, x);
                self.convert(x, &o, t, "unary expression")?;
            }
            ExprKind::Ternary { then_, else_, .. } => {
                for x in [then_, else_] {
                    let o = operand(self, x);
                    self.convert(x, &o, t, "ternary expression")?;
                }
            }
            _ => return err(at(e.span), Category::Unsupported, "this untyped non-constant expression is not supported by Vili (M1 subset)"),
        }
        self.out.types[e.id as usize] = t;
        Ok(())
    }

    fn unary(&mut self, e: &Expr, op: UnaryOp, x: &Expr, hint: Option<Type>) -> PResult<Operand> {
        let o = self.expr(x, hint)?;
        self.expect_value(x, &o)?;
        let t = o.ty;
        if t == Type::Invalid {
            return Ok(Operand::invalid());
        }
        match op {
            UnaryOp::Pos | UnaryOp::Neg => {
                if !t.is_numeric() {
                    return err(
                        at(e.span),
                        Category::InvalidOp,
                        format!("Operator '{}' is only allowed with numeric expressions", if op == UnaryOp::Neg { "-" } else { "+" }),
                    );
                }
                let v = match (&o.val, op) {
                    (Some(v), UnaryOp::Pos) => Some(v.clone()),
                    (Some(ConstVal::Int(i)), UnaryOp::Neg) => {
                        if t.is_unsigned_int() && !i.is_zero() {
                            return err(at(e.span), Category::ConstOverflow, format!("A unsigned constant cannot be negated '-{}'", expr_text(x)));
                        }
                        let v = i.neg();
                        if let Type::Int(it) = t
                            && !it.contains(&v)
                        {
                            return err(
                                at(e.span),
                                Category::ConstOverflow,
                                format!("Numeric value '{}' cannot be represented by '{}'", v.to_decimal(), it.name()),
                            );
                        }
                        Some(ConstVal::Int(v))
                    }
                    (Some(ConstVal::Float(f)), UnaryOp::Neg) => Some(ConstVal::Float(f.neg())),
                    _ => None,
                };
                Ok(Operand::value(t, v))
            }
            UnaryOp::Not => {
                if !t.is_boolean() {
                    return err(at(e.span), Category::InvalidOp, "Operator '!' is only allowed with boolean expressions");
                }
                Ok(Operand::value(
                    t,
                    o.val.map(|v| match v {
                        ConstVal::Bool(b) => ConstVal::Bool(!b),
                        other => other,
                    }),
                ))
            }
            UnaryOp::BitNot => {
                if t.is_untyped() && o.val.is_some() && t.is_integer() {
                    return err(at(e.span), Category::InvalidOp, format!("Bitwise not cannot be applied to untyped constants '~{}'", expr_text(x)));
                }
                if t.is_untyped() && o.val.is_none() {
                    return Ok(Operand::value(t, None));
                }
                let Type::Int(it) = t else {
                    if t.is_boolean() {
                        return Ok(Operand::value(
                            t,
                            o.val.map(|v| match v {
                                ConstVal::Bool(b) => ConstVal::Bool(!b),
                                other => other,
                            }),
                        ));
                    }
                    return err(at(e.span), Category::InvalidOp, "Operator '~' is only allowed with integers");
                };
                let v = o.val.map(|v| match v {
                    ConstVal::Int(i) => {
                        // Typed constants fit in 64 bits.
                        let i = i.to_i128().expect("typed constant");
                        let mask: i128 = (1i128 << it.bits()) - 1;
                        let raw = !i & mask;
                        let sv = if it.signed() && raw >> (it.bits() - 1) & 1 == 1 { raw - (1i128 << it.bits()) } else { raw };
                        ConstVal::Int(BigInt::from_i128(sv))
                    }
                    other => other,
                });
                Ok(Operand::value(t, v))
            }
        }
    }

    fn conversion(&mut self, e: &Expr, to: Type, x: &Expr) -> PResult<Operand> {
        let o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        let from = o.ty;
        if from == Type::Invalid {
            return Ok(Operand::invalid());
        }
        let ok = match (from, to) {
            _ if from == to => true,
            (Type::UntypedString, Type::Cstring) => true,
            (Type::UntypedBool | Type::Bool, Type::Bool) => true,
            (Type::UntypedBool | Type::Bool, Type::Int(_)) => true,
            (f, Type::Int(_) | Type::F32 | Type::F64) if f.is_numeric() => true,
            _ => false,
        };
        if !ok {
            return err(at(x.span), Category::TypeMismatch, format!("Cannot cast '{}' as '{}' from '{}'", expr_text(x), to.name(), from.name()));
        }
        if from.is_untyped() && o.val.is_none() {
            // `u8(1 << n)`: the shifted constant takes the target type (or `int` for floats).
            let t = if matches!(to, Type::Int(_)) { to } else { from.default_type() };
            self.retype(x, t)?;
            return Ok(Operand::value(to, None));
        }
        if let Some(v) = &o.val {
            let v = self.represent(x, v, from, to, true)?;
            if from.is_untyped() {
                self.set_final(x, to, Some(v.clone()));
            }
            let _ = e;
            return Ok(Operand::value(to, Some(v)));
        }
        Ok(Operand::value(to, None))
    }

    fn call(&mut self, e: &Expr, callee: &Expr, args: &[Expr]) -> PResult<Operand> {
        let cop = self.expr(callee, None)?;
        match cop.kind {
            OpKind::TypeExpr(t) => {
                if args.len() != 1 {
                    return err(at(callee.span), Category::ArgCount, format!("Type conversion to '{}' expects exactly 1 argument", t.name()));
                }
                self.out.calls[e.id as usize] = Some(CallTarget::Convert(t));
                return self.conversion(e, t, &args[0]);
            }
            OpKind::ProcRef => {}
            _ => return err(at(callee.span), Category::InvalidOp, format!("'{}' is not a procedure", expr_text(callee))),
        }
        let ExprKind::Ident(_) = &strip_parens(callee).kind else {
            return err(at(callee.span), Category::Unsupported, "indirect calls are not supported by Vili (M1 subset)");
        };
        let sym = self.out.idents[strip_parens(callee).id as usize].unwrap();
        let SymKind::Proc(pid) = self.out.syms[sym].kind else { unreachable!() };
        self.out.calls[e.id as usize] = Some(CallTarget::Proc(pid));
        let p = self.out.procs[pid].clone();
        if args.len() < p.params.len() {
            let missing = &p.param_names[args.len()];
            return err(
                at(callee.span),
                Category::ArgCount,
                format!("Parameter '{missing}' of type '{}' is missing in procedure call", p.params[args.len()].name()),
            );
        }
        if args.len() > p.params.len() && !p.c_vararg {
            return err(
                at(callee.span),
                Category::ArgCount,
                format!("Too many arguments for '{}', expected {} arguments, got {}", p.name, p.params.len(), args.len()),
            );
        }
        for (i, a) in args.iter().enumerate() {
            if let Some(&pt) = p.params.get(i) {
                let o = self.expr(a, Some(pt))?;
                self.expect_value(a, &o)?;
                self.convert(a, &o, pt, "procedure argument")?;
            } else {
                // C variadic argument: untyped constants take their default type
                // (an untyped string becomes a cstring); the lowering applies C promotions.
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                if o.ty == Type::UntypedString {
                    return err(
                        at(a.span),
                        Category::Unsupported,
                        "string literals as #c_vararg arguments (passed as an Odin 'string') are not supported by Vili (M1 subset)",
                    );
                }
                let t = self.default_type_of(a, &o)?;
                self.convert(a, &o, t, "procedure argument")?;
            }
        }
        match p.result {
            Some(t) => Ok(Operand::value(t, None)),
            None => Ok(Operand { ty: Type::Invalid, val: None, kind: OpKind::NoValue }),
        }
    }
}

fn strip_parens(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Paren(inner) => strip_parens(inner),
        _ => e,
    }
}

/// Does `stmts` contain a `break` that targets the enclosing statement?
fn has_break(stmts: &[Stmt], label: Option<&str>, top: bool) -> bool {
    stmts.iter().any(|s| stmt_has_break(s, label, top))
}

fn stmt_has_break(s: &Stmt, label: Option<&str>, top: bool) -> bool {
    match &s.kind {
        StmtKind::Break(None) => top,
        StmtKind::Break(Some(l)) => Some(l.name.as_str()) == label,
        StmtKind::Block(b) => has_break(&b.stmts, label, top),
        StmtKind::Labeled { stmt, .. } => stmt_has_break(stmt, label, top),
        StmtKind::If { then_, else_, .. } => has_break(&then_.stmts, label, top) || else_.as_ref().is_some_and(|e| stmt_has_break(e, label, top)),
        // Unlabeled breaks inside nested loops/switches target those instead.
        StmtKind::For { body, .. } | StmtKind::ForRange { body, .. } => has_break(&body.stmts, label, false),
        StmtKind::Switch { clauses, .. } => clauses.iter().any(|c| has_break(&c.body, label, false)),
        _ => false,
    }
}

fn fold_compare(op: BinaryOp, a: &ConstVal, b: &ConstVal) -> bool {
    use std::cmp::Ordering;
    let ord = match (a, b) {
        (ConstVal::Int(x), ConstVal::Int(y)) => x.partial_cmp(y),
        (ConstVal::Float(x), ConstVal::Float(y)) => x.compare(y),
        (ConstVal::Int(x), ConstVal::Float(y)) => FVal::from_int(x).compare(y),
        (ConstVal::Float(x), ConstVal::Int(y)) => x.compare(&FVal::from_int(y)),
        (ConstVal::Bool(x), ConstVal::Bool(y)) => x.partial_cmp(y),
        _ => None,
    };
    match op {
        BinaryOp::Eq => ord == Some(Ordering::Equal),
        BinaryOp::NotEq => ord != Some(Ordering::Equal),
        BinaryOp::Lt => ord == Some(Ordering::Less),
        BinaryOp::LtEq => matches!(ord, Some(Ordering::Less | Ordering::Equal)),
        BinaryOp::Gt => ord == Some(Ordering::Greater),
        BinaryOp::GtEq => matches!(ord, Some(Ordering::Greater | Ordering::Equal)),
        _ => unreachable!(),
    }
}

fn fold_arith(op: BinaryOp, a: &ConstVal, b: &ConstVal, t: Type) -> Result<ConstVal, String> {
    match (a, b) {
        (ConstVal::Int(x), ConstVal::Int(y)) => Ok(ConstVal::Int(match op {
            BinaryOp::Add => x.add(y),
            BinaryOp::Sub => x.sub(y),
            BinaryOp::Mul => x.mul(y),
            BinaryOp::Quo => x.divrem(y).0,
            BinaryOp::Mod => x.divrem(y).1,
            BinaryOp::ModMod => x.divrem(y).1.add(y).divrem(y).1,
            // Infinite two's-complement semantics, as libtommath's mp_and/mp_or/mp_xor upstream.
            BinaryOp::And => x.bitwise(y, |a, b| a & b),
            BinaryOp::Or => x.bitwise(y, |a, b| a | b),
            BinaryOp::Xor => x.bitwise(y, |a, b| a ^ b),
            BinaryOp::AndNot => x.bitwise(y, |a, b| a & !b),
            _ => unreachable!(),
        })),
        (ConstVal::Float(x), ConstVal::Float(y)) => {
            let r = match (x, y) {
                (FVal::Exact(x), FVal::Exact(y)) => {
                    let q = match op {
                        BinaryOp::Add => x.add(y),
                        BinaryOp::Sub => x.sub(y),
                        BinaryOp::Mul => x.mul(y),
                        BinaryOp::Quo => x.div(y),
                        _ => return Err("operator not valid for floats".into()),
                    };
                    // Upstream `exact_value_rational_arith_result`: oversized results become f64.
                    if q.too_large() { FVal::F64(q.to_f64()) } else { FVal::Exact(q) }
                }
                _ => {
                    let (x, y) = (x.to_f64(), y.to_f64());
                    FVal::F64(match op {
                        BinaryOp::Add => x + y,
                        BinaryOp::Sub => x - y,
                        BinaryOp::Mul => x * y,
                        BinaryOp::Quo => x / y,
                        _ => return Err("operator not valid for floats".into()),
                    })
                }
            };
            Ok(ConstVal::Float(match t {
                Type::F32 => FVal::F64(r.to_f32() as f64),
                Type::F64 => FVal::F64(r.to_f64()),
                _ => r,
            }))
        }
        (ConstVal::Bool(x), ConstVal::Bool(y)) => Ok(ConstVal::Bool(match op {
            BinaryOp::And => x & y,
            BinaryOp::Or => x | y,
            BinaryOp::Xor => x ^ y,
            BinaryOp::AndNot => x & !y,
            _ => return Err("operator not valid for booleans".into()),
        })),
        _ => Err("mixed constant kinds".into()),
    }
}

/// Short source-like rendering of an expression for diagnostics.
pub fn expr_text(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Ident(n) => n.clone(),
        ExprKind::Int(i) => i.to_decimal(),
        ExprKind::Float(text) => text.clone(),
        ExprKind::HexFloat(bits) => format!("0h{bits:016x}"),
        ExprKind::Rune(r) => format!("'{}'", char::from_u32(*r).unwrap_or('?')),
        ExprKind::Str(s) => format!("{:?}", String::from_utf8_lossy(s)),
        ExprKind::Paren(x) => format!("({})", expr_text(x)),
        ExprKind::Unary { op, x } => {
            let o = match op {
                UnaryOp::Pos => "+",
                UnaryOp::Neg => "-",
                UnaryOp::Not => "!",
                UnaryOp::BitNot => "~",
            };
            format!("{o}{}", expr_text(x))
        }
        ExprKind::Binary { op, l, r, .. } => format!("{} {} {}", expr_text(l), op.symbol(), expr_text(r)),
        ExprKind::Ternary { cond, then_, else_ } => format!("{} if {} else {}", expr_text(then_), expr_text(cond), expr_text(else_)),
        ExprKind::Call { callee, args } => {
            format!("{}({})", expr_text(callee), args.iter().map(expr_text).collect::<Vec<_>>().join(", "))
        }
        ExprKind::Cast { ty, x } => format!("cast({}){}", expr_text(ty), expr_text(x)),
    }
}
