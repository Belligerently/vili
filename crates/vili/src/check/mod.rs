//! Name resolution, constant evaluation and type checking for the M1 subset.
//!
//! Modules (M3A): `scope` (symbols, scopes, universe), `decl` (declaration collection and
//! package-level resolution), `typeres` (type expressions), `stmt` (statements, termination),
//! `expr` (operands and operators), `convert` (implicit/explicit conversion, representability),
//! `consteval` (exact constant folding), `call` (procedure resolution).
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
use crate::intern::{FxHashMap, FxHashSet, Sym};
use crate::source::{Category, Diag, PResult, Span};
use crate::types::{ConstVal, Core, FVal, IntTy, TypeId, TypeTable};
use std::rc::Rc;

mod aggr;
mod call;
mod consteval;
mod convert;
mod decl;
mod expr;
mod scope;
mod stmt;
mod typeres;

use consteval::{fold_arith, fold_compare};

type Scope = FxHashMap<Sym, SymId>;

pub type SymId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Local,
    Global(usize),
}

#[derive(Clone, Debug)]
pub enum SymKind {
    Const {
        ty: TypeId,
        val: ConstVal,
    },
    TypeName(TypeId),
    Var {
        ty: TypeId,
        storage: Storage,
        mutable: bool,
        is_param: bool,
    },
    Proc(usize),
    /// A procedure group `proc{a, b}`: candidate procedure indices (resolved per call).
    ProcGroup(Vec<usize>),
    ForeignLib(usize),
    /// A built-in procedure (`len`, `size_of`, ...).
    Builtin(Builtin),
    /// The predeclared `nil`.
    Nil,
    /// A predeclared Odin identifier outside the subset (e.g. `any`, `make`).
    Unsupported,
    /// Package-level declaration not yet resolved (index into `File::decls`).
    Pending(usize),
    /// Resolution in progress (used to detect cycles).
    InProgress,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    /// None for predeclared names that do not occur in the source (never looked up).
    pub name: Option<Sym>,
    pub span: Span,
    pub kind: SymKind,
}

/// Built-in procedures Vili implements (M3B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Len,
    Cap,
    SizeOf,
    AlignOf,
    OffsetOf,
    Card,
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
    pub params: Vec<TypeId>,
    pub param_names: Vec<String>,
    pub param_syms: Vec<SymId>,
    /// Result types (empty: no result).
    pub results: Vec<TypeId>,
    /// Names of named results (empty when the results are unnamed).
    pub result_names: Vec<Name>,
    /// Symbols of named results, set when the body is checked.
    pub result_syms: Vec<SymId>,
    /// Machine-level signature (darwin arm64), computed once every type is complete.
    pub abi: Option<crate::abi::Lowered>,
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
    pub ty: TypeId,
    pub init: Option<ConstVal>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CallTarget {
    Proc(usize),
    Convert(TypeId),
    Builtin(Builtin),
}

/// How a selector expression `x.name` resolves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    /// Field `index` of the struct (or raw union) `x` denotes; `deref` when `x` is a
    /// pointer to it.
    Field { index: u32, deref: bool },
    /// The length of a fixed array `x` used as a value is never a selector; enum members
    /// and other constants are folded instead.
    Const,
}

pub struct Checked {
    /// The type table: every `TypeId` below is an index into it.
    pub tt: TypeTable,
    /// Type of every expression, indexed by `ExprId`.
    pub types: Vec<TypeId>,
    /// Constant value of an expression: index into `const_pool`, 0 for none (M3A: 4 bytes
    /// per expression instead of 64 for `Option<ConstVal>`).
    const_ix: Vec<u32>,
    const_pool: Vec<ConstVal>,
    /// Symbol an identifier expression resolves to, `NO_SYM` for none.
    idents: Vec<u32>,
    /// Call target of each call expression (sparse: only calls have one).
    calls: FxHashMap<u32, CallTarget>,
    pub syms: Vec<Symbol>,
    pub procs: Vec<ProcInfo>,
    pub globals: Vec<GlobalInfo>,
    pub foreign_libs: Vec<String>,
    /// Symbol declared by each local name, keyed by the name's span start (unique per
    /// declared name within one file; a per-compilation key, never persisted).
    pub decl_syms: FxHashMap<u32, SymId>,
    pub main_proc: usize,
    /// Selector resolution, keyed by the selector expression's id.
    pub selections: FxHashMap<u32, Selection>,
    /// Field index of each `name = value` element of a struct compound literal, keyed by
    /// the element's id.
    pub field_elems: FxHashMap<u32, u32>,
    /// Variables whose address is taken (`&x`): they live in memory.
    pub addr_taken: FxHashSet<SymId>,
    /// The variable a type-switch clause declares, keyed by the clause's span start.
    pub clause_syms: FxHashMap<u32, SymId>,
    /// Type assertions used in the two-value form `v, ok := u.(T)`.
    pub ok_asserts: FxHashSet<u32>,
}

#[derive(Clone, Debug)]
enum OpKind {
    Value,
    NoValue,
    TypeExpr(TypeId),
    ProcRef,
    Builtin(Builtin),
    /// Several results of one call.
    Tuple(Rc<[TypeId]>),
}

#[derive(Clone, Debug)]
struct Operand {
    ty: TypeId,
    val: Option<ConstVal>,
    kind: OpKind,
    /// The operand denotes a memory location (`&x` is allowed, assignment if mutable).
    addr: bool,
}

impl Operand {
    fn value(ty: TypeId, val: Option<ConstVal>) -> Operand {
        Operand { ty, val, kind: OpKind::Value, addr: false }
    }
    fn place(ty: TypeId) -> Operand {
        Operand { ty, val: None, kind: OpKind::Value, addr: true }
    }
    fn invalid() -> Operand {
        Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Value, addr: false }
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
    label: Option<Sym>,
    kind: BreakKind,
}

fn err<T>(span: Span, cat: Category, msg: impl Into<String>) -> PResult<T> {
    Err(Diag::new(span, cat, msg))
}

fn at(span: Span) -> Span {
    Span { lo: span.lo, hi: span.lo + 1 }
}

const UNSUPPORTED_BUILTINS: &[&str] = &[
    "any",
    "typeid",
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
    "type_of",
    "type_info_of",
    "typeid_of",
    "abs",
    "min",
    "max",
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
    "ODIN_OS",
    "ODIN_ARCH",
    "ODIN_DEBUG",
];

const NO_SYM: u32 = u32::MAX;

impl Checked {
    pub fn const_of(&self, e: ExprId) -> Option<&ConstVal> {
        match self.const_ix[e.index()] {
            0 => None,
            i => Some(&self.const_pool[i as usize]),
        }
    }
    pub(crate) fn set_const(&mut self, e: ExprId, v: Option<ConstVal>) {
        let slot = &mut self.const_ix[e.index()];
        match (v, *slot) {
            (None, _) => *slot = 0,
            (Some(v), 0) => {
                *slot = u32::try_from(self.const_pool.len()).expect("constant pool overflow");
                self.const_pool.push(v);
            }
            (Some(v), i) => self.const_pool[i as usize] = v,
        }
    }
    pub fn ident(&self, e: ExprId) -> Option<SymId> {
        match self.idents[e.index()] {
            NO_SYM => None,
            s => Some(s as SymId),
        }
    }
    pub(crate) fn set_ident(&mut self, e: ExprId, s: SymId) {
        self.idents[e.index()] = u32::try_from(s).ok().filter(|&s| s != NO_SYM).expect("symbol table overflow");
    }
    pub fn call(&self, e: ExprId) -> Option<CallTarget> {
        self.calls.get(&e.0).copied()
    }
    pub(crate) fn set_call(&mut self, e: ExprId, t: CallTarget) {
        self.calls.insert(e.0, t);
    }
}

pub fn check(file: &File) -> PResult<Checked> {
    let n = file.expr_count();
    let mut c = Checker {
        file,
        out: Checked {
            tt: TypeTable::new(),
            types: vec![TypeId::INVALID; n],
            const_ix: vec![0; n],
            // Slot 0 is the "no value" index; its contents are never read.
            const_pool: vec![ConstVal::Bool(false)],
            idents: vec![NO_SYM; n],
            calls: FxHashMap::default(),
            syms: Vec::new(),
            procs: Vec::new(),
            globals: Vec::new(),
            foreign_libs: Vec::new(),
            decl_syms: FxHashMap::default(),
            main_proc: 0,
            selections: FxHashMap::default(),
            field_elems: FxHashMap::default(),
            addr_taken: FxHashSet::default(),
            clause_syms: FxHashMap::default(),
            ok_asserts: FxHashSet::default(),
        },
        scopes: Vec::new(),
        breakables: Vec::new(),
        cur_proc: None,
        named_types: Vec::new(),
        defer_depth: 0,
    };
    c.run()?;
    Ok(c.out)
}

struct Checker<'a> {
    file: &'a File,
    out: Checked,
    scopes: Vec<Scope>,
    breakables: Vec<Breakable>,
    /// The procedure whose body is being checked.
    cur_proc: Option<usize>,
    /// Named types declared so far (their layouts are checked once all are resolved).
    named_types: Vec<(TypeId, Span)>,
    /// Nesting depth of `defer` statements being checked (no `return` inside).
    defer_depth: u32,
}

impl<'a> Checker<'a> {
    pub(super) fn ex(&self, id: ExprId) -> &'a Expr {
        let f: &'a File = self.file;
        f.expr(id)
    }

    pub(super) fn st(&self, id: StmtId) -> &'a Stmt {
        let f: &'a File = self.file;
        f.stmt(id)
    }

    pub(super) fn ls<T: ListItem>(&self, l: List<T>) -> &'a [T] {
        let f: &'a File = self.file;
        f.list(l)
    }

    pub(super) fn nm(&self, n: &Name) -> &'a str {
        let f: &'a File = self.file;
        f.name(n)
    }

    pub(super) fn sym_str(&self, s: Sym) -> &'a str {
        let f: &'a File = self.file;
        f.str(s)
    }

    pub(super) fn text(&self, e: &Expr) -> String {
        expr_text(self.file, e)
    }
    /// A type's name for diagnostics.
    pub(super) fn tname(&self, t: TypeId) -> String {
        self.out.tt.name(t)
    }
}

fn strip_parens<'f>(f: &'f File, e: &'f Expr) -> &'f Expr {
    match e.kind {
        ExprKind::Paren(inner) => strip_parens(f, f.expr(inner)),
        _ => e,
    }
}

/// Short source-like rendering of an expression for diagnostics.
pub fn expr_text(f: &File, e: &Expr) -> String {
    let t = |x: ExprId| expr_text(f, f.expr(x));
    match e.kind {
        ExprKind::Ident(n) => f.str(n).to_string(),
        ExprKind::Int(i) => f.int(i).to_decimal(),
        ExprKind::Float(text) => f.lit_str(text).to_string(),
        ExprKind::HexFloat(bits) => format!("0h{:016x}", f.hex_bits(bits)),
        ExprKind::Rune(r) => format!("'{}'", char::from_u32(r).unwrap_or('?')),
        ExprKind::Str(s) => format!("{:?}", String::from_utf8_lossy(f.lit(s))),
        ExprKind::Paren(x) => format!("({})", t(x)),
        ExprKind::Unary { op, x } => {
            let o = match op {
                UnaryOp::Pos => "+",
                UnaryOp::Neg => "-",
                UnaryOp::Not => "!",
                UnaryOp::BitNot => "~",
            };
            format!("{o}{}", t(x))
        }
        ExprKind::Binary { op, l, r, .. } => format!("{} {} {}", t(l), op.symbol(), t(r)),
        ExprKind::Ternary { cond, then_, else_ } => format!("{} if {} else {}", t(then_), t(cond), t(else_)),
        ExprKind::Call { callee, args } => {
            format!("{}({})", t(callee), f.list(args).iter().map(|&a| t(a)).collect::<Vec<_>>().join(", "))
        }
        ExprKind::Cast { ty, x } => format!("cast({}){}", t(ty), t(x)),
        ExprKind::Transmute { ty, x } => format!("transmute({}){}", t(ty), t(x)),
        ExprKind::AddrOf(x) => format!("&{}", t(x)),
        ExprKind::Deref(x) => format!("{}^", t(x)),
        ExprKind::Index { x, i } => format!("{}[{}]", t(x), t(i)),
        ExprKind::Slice { x, lo, hi } => format!("{}[{}:{}]", t(x), lo.map(t).unwrap_or_default(), hi.map(t).unwrap_or_default()),
        ExprKind::Selector { x, name } => format!("{}.{}", t(x), f.name(&name)),
        ExprKind::ImplicitSel(name) => format!(".{}", f.name(&name)),
        ExprKind::Compound { ty, elems } => {
            format!("{}{{{}}}", ty.map(t).unwrap_or_default(), f.list(elems).iter().map(|&a| t(a)).collect::<Vec<_>>().join(", "))
        }
        ExprKind::FieldValue { field, value } => format!("{} = {}", t(field), t(value)),
        ExprKind::TypeAssert { x, ty } => format!("{}.({})", t(x), t(ty)),
        ExprKind::Uninit => "---".to_string(),
        ExprKind::PointerType(x) => format!("^{}", t(x)),
        ExprKind::MultiPointerType(x) => format!("[^]{}", t(x)),
        ExprKind::ArrayType { len, elem } => format!("[{}]{}", len.map(t).unwrap_or_else(|| "?".into()), t(elem)),
        ExprKind::SliceType(x) => format!("[]{}", t(x)),
        ExprKind::DistinctType(x) => format!("distinct {}", t(x)),
        ExprKind::TypeLit(i) => match &f.type_lits[i as usize] {
            TypeLit::Struct { .. } => "struct {...}".to_string(),
            TypeLit::Union { .. } => "union {...}".to_string(),
            TypeLit::Enum { .. } => "enum {...}".to_string(),
            TypeLit::BitSet { .. } => "bit_set[...]".to_string(),
        },
        ExprKind::ProcGroup(_) => "proc{...}".to_string(),
    }
}
