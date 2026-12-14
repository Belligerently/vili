//! OIR — the backend-neutral Odin intermediate representation (M1 version).
//!
//! Design (see docs/M1-PROGRESS.md, "Architectural decisions"):
//! * A module is a flat, deterministic list of functions, external (foreign) functions,
//!   globals and read-only data. Every item has a dense numeric id assigned in source
//!   order and a stable symbol name, so a module prints and hashes identically on every run.
//! * Functions are a control-flow graph of basic blocks. Mutable source variables are
//!   typed *locals* (`LocalGet`/`LocalSet`); instruction results are SSA *values* that
//!   are local to the block that defines them. Data flows between blocks only through
//!   locals. This keeps lowering, verification and interpretation simple; backends are
//!   free to promote locals to registers (Cranelift does this via its SSA builder).
//! * Every operation has fully defined semantics (Odin semantics, no undefined
//!   behaviour): wrapping integer arithmetic, trapping division by zero,
//!   `MIN / -1 == MIN`, saturating-then-truncating float→int conversion, and shifts
//!   that yield 0 or the sign fill when the amount is at least the bit width.
//! * Nothing in this crate refers to any particular code generator.

pub mod interp;
pub mod print;
pub mod verify;

use std::fmt;

/// Scalar machine types. Booleans are `I8` holding 0 or 1. `Ptr` is a 64-bit address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
    Ptr,
}

impl Ty {
    pub fn bits(self) -> u32 {
        match self {
            Ty::I8 => 8,
            Ty::I16 => 16,
            Ty::I32 | Ty::F32 => 32,
            Ty::I64 | Ty::F64 | Ty::Ptr => 64,
        }
    }
    pub fn is_int(self) -> bool {
        matches!(self, Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64)
    }
    pub fn is_float(self) -> bool {
        matches!(self, Ty::F32 | Ty::F64)
    }
    pub fn name(self) -> &'static str {
        match self {
            Ty::I8 => "i8",
            Ty::I16 => "i16",
            Ty::I32 => "i32",
            Ty::I64 => "i64",
            Ty::F32 => "f32",
            Ty::F64 => "f64",
            Ty::Ptr => "ptr",
        }
    }
}

macro_rules! id_type {
    ($name:ident, $prefix:literal) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);
        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($prefix, "{}"), self.0)
            }
        }
    };
}

id_type!(ValueId, "v");
id_type!(BlockId, "b");
id_type!(LocalId, "l");
id_type!(FuncId, "f");
id_type!(ExternId, "x");
id_type!(GlobalId, "g");
id_type!(DataId, "d");

/// Calling convention. `Odin` functions take an implicit trailing `context` pointer
/// parameter which is explicit in OIR (always the last parameter, type `Ptr`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CallConv {
    Odin,
    C,
}

/// How a narrow integer is widened at an ABI boundary (Apple arm64: the caller
/// extends 8/16-bit arguments and the callee extends 8/16-bit results to 32 bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ext {
    None,
    Sext,
    Zext,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AbiParam {
    pub ty: Ty,
    pub ext: Ext,
}

impl AbiParam {
    pub fn new(ty: Ty) -> Self {
        AbiParam { ty, ext: Ext::None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sig {
    pub params: Vec<AbiParam>,
    pub ret: Option<AbiParam>,
    pub cc: CallConv,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Linkage {
    /// Visible only inside the object file.
    Local,
    /// Exported global symbol (e.g. `@(export)` procedures and the C `main` entry).
    Export,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    /// Signed division. Traps if the divisor is 0; `MIN / -1 == MIN`.
    SDiv,
    /// Unsigned division. Traps if the divisor is 0.
    UDiv,
    /// Signed (truncated) remainder. Traps if the divisor is 0; `MIN % -1 == 0`.
    SRem,
    /// Unsigned remainder. Traps if the divisor is 0.
    URem,
    And,
    Or,
    Xor,
    /// Shift left; the amount operand may be any integer type and is read as unsigned.
    /// Amount >= bit width yields 0.
    Shl,
    /// Logical shift right; amount >= bit width yields 0.
    LShr,
    /// Arithmetic shift right; amount >= bit width yields the sign fill (0 or -1).
    AShr,
    FAdd,
    FSub,
    FMul,
    FDiv,
}

impl BinOp {
    pub fn is_shift(self) -> bool {
        matches!(self, BinOp::Shl | BinOp::LShr | BinOp::AShr)
    }
    pub fn is_float(self) -> bool {
        matches!(self, BinOp::FAdd | BinOp::FSub | BinOp::FMul | BinOp::FDiv)
    }
    pub fn name(self) -> &'static str {
        match self {
            BinOp::Add => "add",
            BinOp::Sub => "sub",
            BinOp::Mul => "mul",
            BinOp::SDiv => "sdiv",
            BinOp::UDiv => "udiv",
            BinOp::SRem => "srem",
            BinOp::URem => "urem",
            BinOp::And => "and",
            BinOp::Or => "or",
            BinOp::Xor => "xor",
            BinOp::Shl => "shl",
            BinOp::LShr => "lshr",
            BinOp::AShr => "ashr",
            BinOp::FAdd => "fadd",
            BinOp::FSub => "fsub",
            BinOp::FMul => "fmul",
            BinOp::FDiv => "fdiv",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnOp {
    /// Wrapping integer negation.
    Neg,
    /// Bitwise complement.
    Not,
    FNeg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntCC {
    Eq,
    Ne,
    Slt,
    Sle,
    Sgt,
    Sge,
    Ult,
    Ule,
    Ugt,
    Uge,
}

/// Float comparisons. `Ne` is true for unordered operands; all others are false
/// when either operand is NaN (matching Odin/LLVM `une` and ordered compares).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatCC {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastOp {
    Sext,
    Zext,
    Trunc,
    FPromote,
    FDemote,
    SIntToF,
    UIntToF,
    /// Saturate (NaN → 0), then truncate to the target width. The saturation width is
    /// 32 bits when the source is `F32` and the target is at most 32 bits wide, and
    /// 64 bits otherwise: the behaviour observed with the official compiler at `-o:none`
    /// on arm64 (out-of-range conversions are LLVM poison, so this is not a language rule).
    FToSInt,
    /// As `FToSInt`, saturating to the unsigned range (negatives → 0).
    FToUInt,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InstKind {
    /// Integer or pointer constant; `imm` holds the bit pattern (truncated to `ty`).
    Iconst {
        ty: Ty,
        imm: u64,
    },
    Fconst {
        ty: Ty,
        value: f64,
    },
    LocalGet(LocalId),
    LocalSet(LocalId, ValueId),
    GlobalGet(GlobalId),
    GlobalSet(GlobalId, ValueId),
    DataAddr(DataId),
    Bin {
        op: BinOp,
        ty: Ty,
        a: ValueId,
        b: ValueId,
    },
    Un {
        op: UnOp,
        ty: Ty,
        a: ValueId,
    },
    Icmp {
        cc: IntCC,
        ty: Ty,
        a: ValueId,
        b: ValueId,
    },
    Fcmp {
        cc: FloatCC,
        ty: Ty,
        a: ValueId,
        b: ValueId,
    },
    Cast {
        op: CastOp,
        from: Ty,
        to: Ty,
        a: ValueId,
    },
    Call {
        func: FuncId,
        args: Vec<ValueId>,
    },
    /// Call to a foreign function. For C variadic callees, `args[fixed..]` are the
    /// variadic arguments, already promoted to `I32`, `I64`, `F64` or `Ptr`.
    CallExtern {
        ext: ExternId,
        args: Vec<ValueId>,
        fixed: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inst {
    pub result: Option<ValueId>,
    pub kind: InstKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    Jump(BlockId),
    Br {
        cond: ValueId,
        then_: BlockId,
        else_: BlockId,
    },
    Ret(Option<ValueId>),
    /// Control cannot reach here (verified by the frontend); backends emit a trap.
    Unreachable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub insts: Vec<Inst>,
    pub term: Term,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Func {
    /// Stable symbol name, e.g. `main.fib` or, for exported procedures, the export name.
    pub name: String,
    pub sig: Sig,
    pub linkage: Linkage,
    /// Locals; the first `sig.params.len()` locals hold the incoming parameters.
    pub locals: Vec<Ty>,
    /// Result type of every value, indexed by `ValueId`.
    pub value_types: Vec<Ty>,
    /// `blocks[0]` is the entry block.
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Extern {
    pub name: String,
    pub sig: Sig,
    pub variadic: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Global {
    pub name: String,
    pub ty: Ty,
    /// Initial bit pattern (floats as IEEE bits of the stored width).
    pub init: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Module {
    pub name: String,
    pub funcs: Vec<Func>,
    pub externs: Vec<Extern>,
    pub globals: Vec<Global>,
    pub data: Vec<Data>,
}

impl Module {
    pub fn func_by_name(&self, name: &str) -> Option<FuncId> {
        self.funcs.iter().position(|f| f.name == name).map(|i| FuncId(i as u32))
    }
}

/// Incremental function builder used by the frontend's lowering pass.
pub struct FuncBuilder {
    pub func: Func,
    current: Option<BlockId>,
    pending: Vec<Option<Vec<Inst>>>,
}

impl FuncBuilder {
    pub fn new(name: String, sig: Sig, linkage: Linkage) -> Self {
        let locals = sig.params.iter().map(|p| p.ty).collect();
        let mut b = FuncBuilder { func: Func { name, sig, linkage, locals, value_types: Vec::new(), blocks: Vec::new() }, current: None, pending: Vec::new() };
        let entry = b.new_block();
        b.switch_to(entry);
        b
    }

    pub fn new_local(&mut self, ty: Ty) -> LocalId {
        self.func.locals.push(ty);
        LocalId(self.func.locals.len() as u32 - 1)
    }

    pub fn new_block(&mut self) -> BlockId {
        self.func.blocks.push(Block { insts: Vec::new(), term: Term::Unreachable });
        self.pending.push(Some(Vec::new()));
        BlockId(self.func.blocks.len() as u32 - 1)
    }

    pub fn switch_to(&mut self, b: BlockId) {
        assert!(self.pending[b.index()].is_some(), "switching to an already terminated block");
        self.current = Some(b);
    }

    /// True if the current block has not yet been terminated.
    pub fn is_open(&self) -> bool {
        self.current.is_some()
    }

    /// Instructions emitted so far (terminators not included).
    pub fn inst_count(&self) -> usize {
        self.func.blocks.iter().map(|b| b.insts.len()).sum()
    }

    pub fn current_block(&self) -> Option<BlockId> {
        self.current
    }

    fn push(&mut self, kind: InstKind, result_ty: Option<Ty>) -> Option<ValueId> {
        let cur = self.current.expect("emitting into a terminated block");
        let result = result_ty.map(|t| {
            self.func.value_types.push(t);
            ValueId(self.func.value_types.len() as u32 - 1)
        });
        self.pending[cur.index()].as_mut().unwrap().push(Inst { result, kind });
        result
    }

    pub fn ins(&mut self, kind: InstKind, ty: Ty) -> ValueId {
        self.push(kind, Some(ty)).unwrap()
    }

    pub fn ins_void(&mut self, kind: InstKind) {
        self.push(kind, None);
    }

    pub fn call(&mut self, kind: InstKind, ret: Option<Ty>) -> Option<ValueId> {
        self.push(kind, ret)
    }

    pub fn terminate(&mut self, term: Term) {
        let cur = self.current.take().expect("terminating a terminated block");
        let insts = self.pending[cur.index()].take().unwrap();
        self.func.blocks[cur.index()] = Block { insts, term };
    }

    pub fn finish(mut self) -> Func {
        for (i, p) in self.pending.iter_mut().enumerate() {
            if let Some(insts) = p.take() {
                // Blocks never terminated by the frontend are unreachable.
                self.func.blocks[i] = Block { insts, term: Term::Unreachable };
            }
        }
        self.func
    }
}
