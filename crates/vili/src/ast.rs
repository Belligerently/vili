//! Abstract syntax tree for the M1 subset, stored in flat arenas (M3A).
//!
//! Expressions and statements live in typed vectors of the [`File`] and refer to their
//! children by dense ids ([`ExprId`], [`StmtId`]) assigned in parse order; variable-length
//! children (call arguments, statement lists, names, switch clauses) are ranges ([`List`])
//! into shared buffers. Identifiers are interned ([`Sym`]); string and float literal text
//! lives in one byte pool. The checker keys its side tables by `ExprId`.
//!
//! Ids are indices into one file's arenas: they are dense and deterministic (the same
//! source always produces the same ids), but they are not stable across edits and must
//! not be used as persistent keys (see docs/M3A-PROGRESS.md, incremental readiness).

use crate::bignum::BigInt;
use crate::intern::{Interner, Sym};
use crate::source::Span;
use std::marker::PhantomData;

/// Index of an expression in [`File::exprs`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExprId(pub u32);

/// Index of a statement in [`File::stmts`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StmtId(pub u32);

/// Index of a string or float literal's bytes in [`File::lit_ranges`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LitId(pub u32);

/// Index of an integer literal in [`File::ints`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntId(pub u32);

impl ExprId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl StmtId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A contiguous run of `T` in one of the file's shared list buffers.
pub struct List<T> {
    pub start: u32,
    pub len: u32,
    _t: PhantomData<fn() -> T>,
}

impl<T> List<T> {
    pub const EMPTY: List<T> = List { start: 0, len: 0, _t: PhantomData };
    pub fn new(start: u32, len: u32) -> List<T> {
        List { start, len, _t: PhantomData }
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn len(&self) -> usize {
        self.len as usize
    }
}

impl<T> Clone for List<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for List<T> {}
impl<T> PartialEq for List<T> {
    fn eq(&self, o: &Self) -> bool {
        self.start == o.start && self.len == o.len
    }
}
impl<T> std::fmt::Debug for List<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "List[{}..+{}]", self.start, self.len)
    }
}

pub type ExprList = List<ExprId>;
pub type StmtList = List<StmtId>;
pub type NameList = List<Name>;

/// Types that live in one of the file's shared list buffers.
pub trait ListItem: Sized {
    fn buffer(f: &File) -> &[Self];
    fn buffer_mut(f: &mut File) -> &mut Vec<Self>;
}

macro_rules! list_item {
    ($t:ty, $field:ident) => {
        impl ListItem for $t {
            fn buffer(f: &File) -> &[Self] {
                &f.$field
            }
            fn buffer_mut(f: &mut File) -> &mut Vec<Self> {
                &mut f.$field
            }
        }
    };
}
list_item!(ExprId, expr_lists);
list_item!(StmtId, stmt_lists);
list_item!(Name, name_lists);
list_item!(CaseClause, clause_lists);
list_item!(CaseItem, item_lists);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Pos,
    Neg,
    Not,
    BitNot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Quo,
    Mod,
    ModMod,
    And,
    Or,
    Xor,
    AndNot,
    Shl,
    Shr,
    CmpAnd,
    CmpOr,
    /// `x in s` / `x not_in s` (bit_set membership).
    In,
    NotIn,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Quo => "/",
            BinaryOp::Mod => "%",
            BinaryOp::ModMod => "%%",
            BinaryOp::And => "&",
            BinaryOp::Or => "|",
            BinaryOp::Xor => "~",
            BinaryOp::AndNot => "&~",
            BinaryOp::Shl => "<<",
            BinaryOp::Shr => ">>",
            BinaryOp::CmpAnd => "&&",
            BinaryOp::CmpOr => "||",
            BinaryOp::In => "in",
            BinaryOp::NotIn => "not_in",
            BinaryOp::Eq => "==",
            BinaryOp::NotEq => "!=",
            BinaryOp::Lt => "<",
            BinaryOp::LtEq => "<=",
            BinaryOp::Gt => ">",
            BinaryOp::GtEq => ">=",
        }
    }
    pub fn is_comparison(self) -> bool {
        matches!(self, BinaryOp::Eq | BinaryOp::NotEq | BinaryOp::Lt | BinaryOp::LtEq | BinaryOp::Gt | BinaryOp::GtEq)
    }
    pub fn is_logical(self) -> bool {
        matches!(self, BinaryOp::CmpAnd | BinaryOp::CmpOr)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    /// The expression's own index in [`File::exprs`] (kept so passes can take `&Expr`).
    pub id: ExprId,
    pub span: Span,
    pub kind: ExprKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExprKind {
    Ident(Sym),
    /// Integer literals are arbitrary precision, as upstream (`big_int_from_string`).
    Int(IntId),
    /// A float literal's source text; evaluated exactly by the checker. Upstream treats a
    /// literal without '.' and '-' (e.g. `1e3`) as an untyped *integer*.
    Float(LitId),
    /// A `0h` literal: the f64 bit pattern of its value (exact; f32 patterns are widened),
    /// stored as 8 little-endian bytes in the literal pool.
    HexFloat(LitId),
    Rune(u32),
    Str(LitId),
    Paren(ExprId),
    Unary {
        op: UnaryOp,
        x: ExprId,
    },
    Binary {
        op: BinaryOp,
        op_span: Span,
        l: ExprId,
        r: ExprId,
    },
    /// `c ? a : b` and `a if c else b`.
    Ternary {
        cond: ExprId,
        then_: ExprId,
        else_: ExprId,
    },
    /// Procedure call or type conversion `T(x)` (decided by the checker).
    Call {
        callee: ExprId,
        args: ExprList,
    },
    /// `cast(T)x`.
    Cast {
        ty: ExprId,
        x: ExprId,
    },
    /// `transmute(T)x`.
    Transmute {
        ty: ExprId,
        x: ExprId,
    },
    // ---- M3B
    /// `&x`.
    AddrOf(ExprId),
    /// `p^`.
    Deref(ExprId),
    /// `a[i]`.
    Index {
        x: ExprId,
        i: ExprId,
    },
    /// `a[lo:hi]` (either bound may be omitted).
    Slice {
        x: ExprId,
        lo: Option<ExprId>,
        hi: Option<ExprId>,
    },
    /// `x.name` (field, enum member of a type, or a pointer's field).
    Selector {
        x: ExprId,
        name: Name,
    },
    /// `.name` (enum member inferred from context).
    ImplicitSel(Name),
    /// `T{...}` or `{...}` (type from context); elements may be `FieldValue`.
    Compound {
        ty: Option<ExprId>,
        elems: ExprList,
    },
    /// `name = value` or `index = value` inside a compound literal.
    FieldValue {
        field: ExprId,
        value: ExprId,
    },
    /// `x.(T)`.
    TypeAssert {
        x: ExprId,
        ty: ExprId,
    },
    /// `---`.
    Uninit,
    /// `^T`.
    PointerType(ExprId),
    /// `[^]T`.
    MultiPointerType(ExprId),
    /// `[N]T`; `len` is None for `[?]T`.
    ArrayType {
        len: Option<ExprId>,
        elem: ExprId,
    },
    /// `[]T`.
    SliceType(ExprId),
    /// `distinct T`.
    DistinctType(ExprId),
    /// `struct {...}`, `union {...}`, `enum {...}`, `bit_set[...]`: index into
    /// [`File::type_lits`].
    TypeLit(u32),
    /// `proc{a, b, c}`.
    ProcGroup(ExprList),
}

/// Bodies of record, enum and bit_set type literals (kept out of `ExprKind` so it stays
/// small; they are rare compared with expressions).
#[derive(Clone, Debug, PartialEq)]
pub enum TypeLit {
    Struct {
        /// `a, b: T` groups.
        fields: Vec<(Vec<Name>, ExprId)>,
        packed: bool,
        raw_union: bool,
        align: Option<ExprId>,
    },
    Union {
        variants: Vec<ExprId>,
        no_nil: bool,
        shared_nil: bool,
        align: Option<ExprId>,
    },
    Enum {
        base: Option<ExprId>,
        fields: Vec<(Name, Option<ExprId>)>,
    },
    BitSet {
        /// An enum type or a range `lo..=hi` / `lo..<hi` (a `Binary`-free `ExprKind::Range`
        /// is not used: the bounds are kept here).
        elem: Option<ExprId>,
        range: Option<(ExprId, ExprId, bool)>,
        underlying: Option<ExprId>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Name {
    pub sym: Sym,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub stmts: StmtList,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CaseItem {
    Single(ExprId),
    Range { lo: ExprId, hi: ExprId, inclusive: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaseClause {
    /// Empty for the default clause `case:`.
    pub items: List<CaseItem>,
    pub body: StmtList,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub id: StmtId,
    pub span: Span,
    pub kind: StmtKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StmtKind {
    Expr(ExprId),
    /// `lhs = rhs` (op None) or `lhs op= rhs`.
    Assign {
        lhs: ExprList,
        op: Option<BinaryOp>,
        op_span: Span,
        rhs: ExprList,
    },
    /// `a, b := x, y`, `a: T = x`, `a: T`.
    Var {
        names: NameList,
        ty: Option<ExprId>,
        values: ExprList,
    },
    /// Local constant `N :: x` or `N : T : x`.
    Const {
        names: NameList,
        ty: Option<ExprId>,
        values: ExprList,
    },
    If {
        init: Option<StmtId>,
        cond: ExprId,
        then_: Block,
        else_: Option<StmtId>,
    },
    For {
        label: Option<Name>,
        init: Option<StmtId>,
        cond: Option<ExprId>,
        post: Option<StmtId>,
        body: Block,
    },
    ForRange {
        label: Option<Name>,
        var: Option<Name>,
        lo: ExprId,
        hi: ExprId,
        inclusive: bool,
        body: Block,
    },
    Switch {
        label: Option<Name>,
        init: Option<StmtId>,
        tag: Option<ExprId>,
        clauses: List<CaseClause>,
        partial: bool,
    },
    Return(ExprList),
    /// `defer stmt`.
    Defer(StmtId),
    /// `for v in x`, `for v, i in x` over an array, slice or string; `vals` holds the value
    /// and index names (`_` allowed); the first may be addressed with `&` (by reference).
    ForIn {
        label: Option<Name>,
        vals: NameList,
        by_ref: bool,
        x: ExprId,
        body: Block,
    },
    /// `switch v in u { case T: ... }`; case items are types (`nil` allowed).
    TypeSwitch {
        label: Option<Name>,
        var: Name,
        by_ref: bool,
        x: ExprId,
        clauses: List<CaseClause>,
        partial: bool,
    },
    Break(Option<Name>),
    Continue(Option<Name>),
    Fallthrough,
    Block(Block),
    /// `label: if ... {}` or `label: {}` (only `break label` may target it).
    Labeled {
        label: Name,
        stmt: StmtId,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Name,
    pub ty: ExprId,
    /// `#c_vararg args: ..any`
    pub c_vararg: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcLit {
    pub span: Span,
    /// Calling convention string, e.g. `"c"`; None means the default `"odin"`.
    pub cc: Option<(String, Span)>,
    pub params: Vec<Param>,
    /// Results: `-> T` is one unnamed result; `-> (a: T, b: U)` named ones.
    pub results: Vec<(Option<Name>, ExprId)>,
    /// `-> !`
    pub diverging: bool,
    /// None for foreign declarations (`---`).
    pub body: Option<Block>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    pub name: Name,
    pub value: Option<ExprId>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Decl {
    /// `name :: value` / `name : T : value` (constants, type aliases).
    Const {
        name: Name,
        ty: Option<ExprId>,
        value: ExprId,
    },
    /// `name :: proc(...) {...}`
    Proc {
        name: Name,
        attrs: Vec<Attribute>,
        lit: ProcLit,
    },
    /// Global variables.
    Var {
        names: NameList,
        ty: Option<ExprId>,
        values: ExprList,
        span: Span,
    },
    ForeignImport {
        name: Name,
        path: String,
        path_span: Span,
    },
    ForeignBlock {
        lib: Name,
        procs: Vec<(Name, ProcLit)>,
    },
}

/// One parsed source file: declarations plus the arenas every id refers to.
#[derive(Default, Debug)]
pub struct File {
    pub package: Name,
    pub decls: Vec<Decl>,
    pub exprs: Vec<Expr>,
    pub stmts: Vec<Stmt>,
    pub expr_lists: Vec<ExprId>,
    pub stmt_lists: Vec<StmtId>,
    pub name_lists: Vec<Name>,
    pub clause_lists: Vec<CaseClause>,
    pub item_lists: Vec<CaseItem>,
    pub ints: Vec<BigInt>,
    /// Literal bytes: string literal contents (decoded) and float literal text.
    pub lit_bytes: Vec<u8>,
    pub lit_ranges: Vec<(u32, u32)>,
    pub names: Interner,
    pub type_lits: Vec<TypeLit>,
    /// Byte offset where each source file of the package starts (multi-file packages are
    /// parsed into one arena; spans are offsets into the concatenated text).
    pub file_starts: Vec<u32>,
}

impl File {
    pub fn expr(&self, id: ExprId) -> &Expr {
        &self.exprs[id.index()]
    }
    pub fn stmt(&self, id: StmtId) -> &Stmt {
        &self.stmts[id.index()]
    }
    pub fn list<T: ListItem>(&self, l: List<T>) -> &[T] {
        &T::buffer(self)[l.start as usize..(l.start + l.len) as usize]
    }
    /// Append `items` to the shared buffer for `T` and return their range.
    pub fn push_list<T: ListItem>(&mut self, items: impl IntoIterator<Item = T>) -> List<T> {
        let buf = T::buffer_mut(self);
        let start = buf.len() as u32;
        buf.extend(items);
        List::new(start, buf.len() as u32 - start)
    }
    pub fn expr_count(&self) -> usize {
        self.exprs.len()
    }
    /// Text of an interned identifier.
    pub fn str(&self, s: Sym) -> &str {
        self.names.get(s)
    }
    pub fn name(&self, n: &Name) -> &str {
        self.names.get(n.sym)
    }
    pub fn lit(&self, id: LitId) -> &[u8] {
        let (a, b) = self.lit_ranges[id.0 as usize];
        &self.lit_bytes[a as usize..b as usize]
    }
    /// Float literal text (ASCII by construction).
    pub fn lit_str(&self, id: LitId) -> &str {
        std::str::from_utf8(self.lit(id)).expect("float literal text is ASCII")
    }
    pub fn add_lit(&mut self, bytes: &[u8]) -> LitId {
        let a = self.lit_bytes.len() as u32;
        self.lit_bytes.extend_from_slice(bytes);
        self.lit_ranges.push((a, self.lit_bytes.len() as u32));
        LitId(self.lit_ranges.len() as u32 - 1)
    }
    pub fn hex_bits(&self, id: LitId) -> u64 {
        u64::from_le_bytes(self.lit(id).try_into().expect("8-byte hex float"))
    }
    pub fn int(&self, id: IntId) -> &BigInt {
        &self.ints[id.0 as usize]
    }
}
