//! Abstract syntax tree for the M1 subset.
//!
//! Every expression carries a dense `ExprId` (assigned in parse order) that the
//! checker uses to key its side tables (types, constant values, resolutions).

use crate::source::Span;

pub type ExprId = u32;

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
    pub id: ExprId,
    pub span: Span,
    pub kind: ExprKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Ident(String),
    /// Integer literals are arbitrary precision, as upstream (`big_int_from_string`).
    Int(crate::bignum::BigInt),
    /// A float literal's source text; evaluated exactly by the checker. Upstream treats a
    /// literal without '.' and '-' (e.g. `1e3`) as an untyped *integer*.
    Float(String),
    /// A `0h` literal: the f64 bit pattern of its value (exact; f32 patterns are widened).
    HexFloat(u64),
    Rune(u32),
    Str(Vec<u8>),
    Paren(Box<Expr>),
    Unary {
        op: UnaryOp,
        x: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        op_span: Span,
        l: Box<Expr>,
        r: Box<Expr>,
    },
    /// `c ? a : b` and `a if c else b`.
    Ternary {
        cond: Box<Expr>,
        then_: Box<Expr>,
        else_: Box<Expr>,
    },
    /// Procedure call or type conversion `T(x)` (decided by the checker).
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `cast(T)x`.
    Cast {
        ty: Box<Expr>,
        x: Box<Expr>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CaseItem {
    Single(Expr),
    Range { lo: Expr, hi: Expr, inclusive: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaseClause {
    /// Empty for the default clause `case:`.
    pub items: Vec<CaseItem>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub span: Span,
    pub kind: StmtKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    Expr(Expr),
    /// `lhs = rhs` (op None) or `lhs op= rhs`.
    Assign {
        lhs: Vec<Expr>,
        op: Option<BinaryOp>,
        op_span: Span,
        rhs: Vec<Expr>,
    },
    /// `a, b := x, y`, `a: T = x`, `a: T`.
    Var {
        names: Vec<Name>,
        ty: Option<Expr>,
        values: Vec<Expr>,
    },
    /// Local constant `N :: x` or `N : T : x`.
    Const {
        names: Vec<Name>,
        ty: Option<Expr>,
        values: Vec<Expr>,
    },
    If {
        init: Option<Box<Stmt>>,
        cond: Expr,
        then_: Block,
        else_: Option<Box<Stmt>>,
    },
    For {
        label: Option<Name>,
        init: Option<Box<Stmt>>,
        cond: Option<Expr>,
        post: Option<Box<Stmt>>,
        body: Block,
    },
    ForRange {
        label: Option<Name>,
        var: Option<Name>,
        lo: Expr,
        hi: Expr,
        inclusive: bool,
        body: Block,
    },
    Switch {
        label: Option<Name>,
        init: Option<Box<Stmt>>,
        tag: Option<Expr>,
        clauses: Vec<CaseClause>,
    },
    Return(Option<Expr>),
    Break(Option<Name>),
    Continue(Option<Name>),
    Fallthrough,
    Block(Block),
    /// `label: if ... {}` or `label: {}` (only `break label` may target it).
    Labeled {
        label: Name,
        stmt: Box<Stmt>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Name,
    pub ty: Expr,
    /// `#c_vararg args: ..any`
    pub c_vararg: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcLit {
    pub span: Span,
    /// Calling convention string, e.g. `"c"`; None means the default `"odin"`.
    pub cc: Option<(String, Span)>,
    pub params: Vec<Param>,
    pub result: Option<Expr>,
    /// `-> !`
    pub diverging: bool,
    /// None for foreign declarations (`---`).
    pub body: Option<Block>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    pub name: Name,
    pub value: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Decl {
    /// `name :: value` / `name : T : value` (constants, type aliases).
    Const {
        name: Name,
        ty: Option<Expr>,
        value: Expr,
    },
    /// `name :: proc(...) {...}`
    Proc {
        name: Name,
        attrs: Vec<Attribute>,
        lit: ProcLit,
    },
    /// Global variables.
    Var {
        names: Vec<Name>,
        ty: Option<Expr>,
        values: Vec<Expr>,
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

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub package: Name,
    pub decls: Vec<Decl>,
    pub expr_count: u32,
}
