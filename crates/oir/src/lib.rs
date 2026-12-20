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
pub mod opt;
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
    /// A 128-bit vector (M7.5): only bits; each vector instruction names how it reads the
    /// lanes (`Lanes`). Loaded and stored as 16 bytes; it is passed in a SIMD register.
    V128,
}

impl Ty {
    pub fn bits(self) -> u32 {
        match self {
            Ty::I8 => 8,
            Ty::I16 => 16,
            Ty::I32 | Ty::F32 => 32,
            Ty::I64 | Ty::F64 | Ty::Ptr => 64,
            Ty::V128 => 128,
        }
    }
    /// Is it held in a SIMD&FP register (`F32`, `F64`, `V128`)?
    pub fn is_simd_reg(self) -> bool {
        matches!(self, Ty::F32 | Ty::F64 | Ty::V128)
    }
    pub fn bytes(self) -> u32 {
        self.bits() / 8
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
            Ty::V128 => "v128",
        }
    }
}

/// How a vector instruction reads a `V128` (M7.5): the lanes' type and count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lanes {
    I8x16,
    I16x8,
    I32x4,
    I64x2,
    F32x4,
    F64x2,
}

impl Lanes {
    /// The scalar type of one lane.
    pub fn lane(self) -> Ty {
        match self {
            Lanes::I8x16 => Ty::I8,
            Lanes::I16x8 => Ty::I16,
            Lanes::I32x4 => Ty::I32,
            Lanes::I64x2 => Ty::I64,
            Lanes::F32x4 => Ty::F32,
            Lanes::F64x2 => Ty::F64,
        }
    }
    pub fn count(self) -> u32 {
        128 / self.lane().bits()
    }
    pub fn is_float(self) -> bool {
        matches!(self, Lanes::F32x4 | Lanes::F64x2)
    }
    /// The lanes of `n` elements of `ty`, when they fill 128 bits.
    pub fn of(ty: Ty, n: u32) -> Option<Lanes> {
        let l = match ty {
            Ty::I8 => Lanes::I8x16,
            Ty::I16 => Lanes::I16x8,
            Ty::I32 => Lanes::I32x4,
            Ty::I64 => Lanes::I64x2,
            Ty::F32 => Lanes::F32x4,
            Ty::F64 => Lanes::F64x2,
            _ => return None,
        };
        (l.count() == n).then_some(l)
    }
    pub fn name(self) -> &'static str {
        match self {
            Lanes::I8x16 => "i8x16",
            Lanes::I16x8 => "i16x8",
            Lanes::I32x4 => "i32x4",
            Lanes::I64x2 => "i64x2",
            Lanes::F32x4 => "f32x4",
            Lanes::F64x2 => "f64x2",
        }
    }
}

/// A lane-wise vector operation (M7.5). Integer lanes wrap. `Min`/`Max` are Odin's
/// `simd_min`/`simd_max`: `a < b ? a : b` and `a > b ? a : b` per lane (for floats an
/// ordered compare, so a NaN in `a` or `b` gives `b`); `SMin`.. compare integer lanes as
/// signed, `UMin`.. as unsigned. `AndNot` is `a & ~b`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VecOp {
    Add,
    Sub,
    /// Not for `I64x2` (verified).
    Mul,
    /// Float lanes only.
    Div,
    And,
    Or,
    Xor,
    AndNot,
    SMin,
    SMax,
    UMin,
    UMax,
    /// Float lanes only.
    FMin,
    /// Float lanes only.
    FMax,
    /// Saturating integer arithmetic (M7.5: `simd_saturating_add`/`_sub`); integer lanes.
    SAddSat,
    UAddSat,
    SSubSat,
    USubSat,
    /// Shift each lane of `a` by the signed low byte of the same lane of `b` (M7.5, NEON
    /// `ushl`/`sshl`): left when non-negative, right (logical for `Ushl`, arithmetic for
    /// `Sshl`) when negative. A left or logical right shift by the lane width or more gives
    /// 0; an arithmetic right shift by that much gives the sign fill. Integer lanes.
    Ushl,
    Sshl,
}

impl VecOp {
    pub fn name(self) -> &'static str {
        match self {
            VecOp::Add => "add",
            VecOp::Sub => "sub",
            VecOp::Mul => "mul",
            VecOp::Div => "div",
            VecOp::And => "and",
            VecOp::Or => "or",
            VecOp::Xor => "xor",
            VecOp::AndNot => "andnot",
            VecOp::SMin => "smin",
            VecOp::SMax => "smax",
            VecOp::UMin => "umin",
            VecOp::UMax => "umax",
            VecOp::FMin => "fmin",
            VecOp::FMax => "fmax",
            VecOp::SAddSat => "sqadd",
            VecOp::UAddSat => "uqadd",
            VecOp::SSubSat => "sqsub",
            VecOp::USubSat => "uqsub",
            VecOp::Ushl => "ushl",
            VecOp::Sshl => "sshl",
        }
    }
    /// Is it valid for these lanes?
    pub fn allows(self, l: Lanes) -> bool {
        match self {
            VecOp::Add | VecOp::Sub | VecOp::And | VecOp::Or | VecOp::Xor | VecOp::AndNot => true,
            VecOp::Mul => l != Lanes::I64x2,
            VecOp::Div | VecOp::FMin | VecOp::FMax => l.is_float(),
            VecOp::SMin | VecOp::SMax | VecOp::UMin | VecOp::UMax => !l.is_float() && l != Lanes::I64x2,
            VecOp::SAddSat | VecOp::UAddSat | VecOp::SSubSat | VecOp::USubSat | VecOp::Ushl | VecOp::Sshl => !l.is_float(),
        }
    }
}

/// A lane-wise vector unary operation (M7.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VecUn {
    /// Wrapping integer negation, or float sign flip.
    Neg,
    /// Bitwise complement.
    Not,
}

/// A lane-wise comparison (M7.5): each result lane is all ones when it holds, else zero.
/// Integer lanes use `IntCC`'s signedness; float lanes use `FloatCC` (`Ne` unordered, the
/// others ordered).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VecCC {
    Int(IntCC),
    Float(FloatCC),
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
id_type!(SlotId, "s");
id_type!(StaticId, "st");
id_type!(SigId, "sig");

/// Calling convention. `Odin` functions take an implicit trailing `context` pointer
/// parameter which is explicit in OIR (always the last parameter, type `Ptr`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum CallConv {
    #[default]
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

/// A machine-level signature. Aggregates never appear here: the frontend's ABI lowering
/// (darwin arm64 AAPCS64, `vili::abi`) has already split them into scalar parts, inserted
/// filler parameters where the AAPCS assigns no register to a part, and chosen indirect
/// passing; backends assign `params` in order with the plain scalar rules.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Sig {
    pub params: Vec<AbiParam>,
    /// The first result (x0 or v0).
    pub ret: Option<AbiParam>,
    /// Further results, returned in the next registers of their class (x1.., v1..; at most
    /// 7 more of each). Requires `ret`. Read at a call site with `CallResult`, returned with
    /// `Term::RetN`.
    pub rets: Vec<AbiParam>,
    /// `params[0]` (a `Ptr`) is the indirect result address, passed in x8 instead of x0.
    pub sret: bool,
    pub cc: CallConv,
}

impl Sig {
    /// A signature with at most one result and no indirect result.
    pub fn simple(params: Vec<AbiParam>, ret: Option<AbiParam>, cc: CallConv) -> Sig {
        Sig { params, ret, rets: Vec::new(), sret: false, cc }
    }
    /// All results in order (`ret` then `rets`).
    pub fn results(&self) -> impl Iterator<Item = &AbiParam> {
        self.ret.iter().chain(self.rets.iter())
    }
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
    /// The high half of the unsigned double-width product: `(zext(a) * zext(b)) >> bits`
    /// (M6; `umulh` for 64-bit operands). Used for 128-bit multiplication.
    UMulHi,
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
            BinOp::UMulHi => "umulhi",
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
    /// Leading zero bits within the type's width (M4).
    Clz,
    /// Trailing zero bits within the type's width (the width for zero).
    Ctz,
    /// Byte order reversal within the type's width.
    Bswap,
    /// Square root (IEEE, round to nearest).
    FSqrt,
    /// Round to an integral value towards +inf, -inf, zero, or to nearest with ties to even
    /// (M7.5, the lanes of `simd_ceil/floor/trunc/nearest`; NaN stays NaN).
    FCeil,
    FFloor,
    FTrunc,
    FNearest,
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
    /// `Ptr` → `I64` and back, bit-preserving (provenance is kept; see docs/OIR-MEMORY.md).
    PtrToInt,
    IntToPtr,
    /// Saturate (NaN → 0), then truncate to the target width. The saturation width is
    /// 32 bits when the source is `F32` and the target is at most 32 bits wide, and
    /// 64 bits otherwise: the behaviour observed with the official compiler at `-o:none`
    /// on arm64 (out-of-range conversions are LLVM poison, so this is not a language rule).
    FToSInt,
    /// As `FToSInt`, saturating to the unsigned range (negatives → 0).
    FToUInt,
}

/// AArch64 encodings shared by both backends (M7.5, MR-25: the Cranelift backend repeated
/// the native encoder's constants).
pub mod aarch64 {
    /// `mrs x0, CNTVCT_EL0`: [`super::InstKind::ReadCycleCounter`] (OR in the destination
    /// register number).
    pub const MRS_CNTVCT_EL0: u32 = 0xd53b_e040;
    /// `mrs x0, CNTFRQ_EL0`: `ReadCycleCounter { frequency: true }`.
    pub const MRS_CNTFRQ_EL0: u32 = 0xd53b_e000;
}

/// The memory ordering of an atomic operation (upstream `Atomic_Memory_Order`; M7). Consume
/// is treated as Acquire, as upstream maps it to LLVM's `acquire`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AtomicOrder {
    Relaxed,
    Consume,
    Acquire,
    Release,
    AcqRel,
    SeqCst,
}

impl AtomicOrder {
    /// The `Atomic_Memory_Order` value `v` (0..=5).
    pub fn from_odin(v: i64) -> Option<AtomicOrder> {
        Some(match v {
            0 => AtomicOrder::Relaxed,
            1 => AtomicOrder::Consume,
            2 => AtomicOrder::Acquire,
            3 => AtomicOrder::Release,
            4 => AtomicOrder::AcqRel,
            5 => AtomicOrder::SeqCst,
            _ => return None,
        })
    }
    /// Does it order later accesses after this one (acquire semantics)?
    pub fn acquires(self) -> bool {
        matches!(self, AtomicOrder::Consume | AtomicOrder::Acquire | AtomicOrder::AcqRel | AtomicOrder::SeqCst)
    }
    /// Does it order earlier accesses before this one (release semantics)?
    pub fn releases(self) -> bool {
        matches!(self, AtomicOrder::Release | AtomicOrder::AcqRel | AtomicOrder::SeqCst)
    }
    pub fn name(self) -> &'static str {
        match self {
            AtomicOrder::Relaxed => "relaxed",
            AtomicOrder::Consume => "consume",
            AtomicOrder::Acquire => "acquire",
            AtomicOrder::Release => "release",
            AtomicOrder::AcqRel => "acq_rel",
            AtomicOrder::SeqCst => "seq_cst",
        }
    }
}

/// The operation of an atomic read-modify-write (M7). The result is the previous value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RmwOp {
    Add,
    Sub,
    And,
    /// `~(old & val)`.
    Nand,
    Or,
    Xor,
    /// Store `val`.
    Xchg,
}

impl RmwOp {
    pub fn name(self) -> &'static str {
        match self {
            RmwOp::Add => "add",
            RmwOp::Sub => "sub",
            RmwOp::And => "and",
            RmwOp::Nand => "nand",
            RmwOp::Or => "or",
            RmwOp::Xor => "xor",
            RmwOp::Xchg => "xchg",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// Call; the arguments are `Func::args(args)`.
    Call {
        func: FuncId,
        args: Args,
    },
    /// Call to a foreign function. For C variadic callees, `args[fixed..]` are the
    /// variadic arguments, already promoted to `I32`, `I64`, `F64` or `Ptr`.
    CallExtern {
        ext: ExternId,
        args: Args,
        fixed: u32,
    },
    /// Result `idx` (>= 1) of the call just before: a call whose callee returns several
    /// values (`Sig::rets`) yields its first result itself, and must be followed directly by
    /// one `CallResult` per further result, in order (verified).
    CallResult {
        idx: u32,
    },
    /// Address of a function of this module (M4: procedure values).
    FuncAddr(FuncId),
    /// Address of a foreign function (M4).
    ExternAddr(ExternId),
    /// Call through a function address (`callee`, a `Ptr`) with signature `sig` (M4). Not
    /// C variadic. Multiple results as for `Call`.
    CallIndirect {
        callee: ValueId,
        sig: SigId,
        args: Args,
    },
    // ---- memory (M3B; semantics in docs/OIR-MEMORY.md)
    /// Address of the current activation's stack slot.
    SlotAddr(SlotId),
    /// Address of a static.
    StaticAddr(StaticId),
    /// `ptr + idx * scale + off` (modulo 2^64); `idx` is a signed `I64`.
    PtrAdd {
        ptr: ValueId,
        idx: Option<ValueId>,
        scale: u32,
        off: i32,
    },
    /// Read a `ty` at `ptr + off`.
    Load {
        ty: Ty,
        ptr: ValueId,
        off: i32,
    },
    /// Write `val` (of type `ty`) at `ptr + off`.
    Store {
        ty: Ty,
        ptr: ValueId,
        off: i32,
        val: ValueId,
    },
    /// Copy `size` bytes from `src` to `dst`, as `memmove`: the ranges may overlap (M5.5).
    MemCopy {
        dst: ValueId,
        src: ValueId,
        size: u32,
    },
    /// Zero `size` bytes at `dst`.
    MemZero {
        dst: ValueId,
        size: u32,
    },
    /// Trap unless `idx < len` (unsigned `I64`).
    BoundsCheck {
        idx: ValueId,
        len: ValueId,
    },
    /// Trap unless `lo <= hi <= len` (unsigned `I64`).
    SliceCheck {
        lo: ValueId,
        hi: ValueId,
        len: ValueId,
    },
    // ---- atomics (M7). `ty` is an integer type (`I8`..`I64`); the address is aligned to
    // its size (the checker requires it). Each is a single-copy-atomic access with the
    // given ordering, never removed, merged or reordered with other memory accesses.
    /// Read a `ty` at `ptr`.
    AtomicLoad {
        ty: Ty,
        ptr: ValueId,
        order: AtomicOrder,
    },
    /// Write `val` at `ptr`.
    AtomicStore {
        ty: Ty,
        ptr: ValueId,
        val: ValueId,
        order: AtomicOrder,
    },
    /// Replace the `ty` at `ptr` by `op(old, val)`; the result is `old`.
    AtomicRmw {
        op: RmwOp,
        ty: Ty,
        ptr: ValueId,
        val: ValueId,
        order: AtomicOrder,
    },
    /// If the `ty` at `ptr` equals `expected`, replace it by `new`; the result is the value
    /// read (the exchange happened when it equals `expected`). Never fails spuriously.
    AtomicCas {
        ty: Ty,
        ptr: ValueId,
        expected: ValueId,
        new: ValueId,
        success: AtomicOrder,
        failure: AtomicOrder,
    },
    /// A memory fence (`thread`), or one only against signal handlers on this thread
    /// (`!thread`: no instruction, but still a barrier to reordering).
    Fence {
        order: AtomicOrder,
        thread: bool,
    },
    /// A spin-wait hint (`intrinsics.cpu_relax`; upstream emits `isb` on arm64). No effect
    /// on memory; never removed.
    SpinHint,
    /// `intrinsics.read_cycle_counter` (M7): the i64 value of the virtual counter
    /// (`mrs CNTVCT_EL0` on arm64, as upstream's LLVM `readcyclecounter`); with
    /// `frequency`, `read_cycle_counter_frequency`: its frequency in Hz (`mrs CNTFRQ_EL0`,
    /// upstream's inline asm). Every execution reads it anew: never removed, merged or moved.
    ReadCycleCounter {
        frequency: bool,
    },
    /// `intrinsics.alloca` (M7): `size` (i64) bytes of uninitialised stack memory aligned to
    /// `align` (a power of two), live until the function returns. Each execution allocates
    /// anew (inside a loop too); never removed or merged.
    Alloca {
        size: ValueId,
        align: u32,
    },
    // ---- vectors (M7.5). Operands and results are `V128` unless stated.
    /// `op` lane by lane.
    VBin {
        op: VecOp,
        lanes: Lanes,
        a: ValueId,
        b: ValueId,
    },
    VUn {
        op: VecUn,
        lanes: Lanes,
        a: ValueId,
    },
    /// Each lane all ones where `cc` holds, else zero.
    VCmp {
        cc: VecCC,
        lanes: Lanes,
        a: ValueId,
        b: ValueId,
    },
    /// Every lane set to the scalar `a` (of type `lanes.lane()`).
    VSplat {
        lanes: Lanes,
        a: ValueId,
    },
    /// `v` with lane `lane` set to the scalar `a` (of type `lanes.lane()`; M7.5: 16-byte
    /// `#simd` literals built in a register).
    VInsert {
        lanes: Lanes,
        v: ValueId,
        lane: u8,
        a: ValueId,
    },
    /// Bitwise select: `(mask & a) | (~mask & b)`.
    VSelect {
        mask: ValueId,
        a: ValueId,
        b: ValueId,
    },
}

/// A call's argument list: a range of the function's shared operand buffer
/// (`Func::operands`), so instructions are fixed-size and own no heap memory (M3A).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Args {
    pub start: u32,
    pub len: u32,
}

impl Args {
    pub fn len(self) -> usize {
        self.len as usize
    }
    pub fn is_empty(self) -> bool {
        self.len == 0
    }
}

/// A block's instructions: a range of `Func::insts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct InstRange {
    pub start: u32,
    pub len: u32,
}

impl InstRange {
    pub fn len(self) -> usize {
        self.len as usize
    }
    pub fn is_empty(self) -> bool {
        self.len == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// Return several values (`Sig::ret` then `Sig::rets`); used exactly when the function
    /// has further results. The values are `Func::args`.
    RetN(Args),
    /// Control cannot reach here (verified by the frontend); backends emit a trap.
    Unreachable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// This block's instructions in `Func::insts` (see `Func::block_insts`).
    pub insts: InstRange,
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
    /// Instructions of all blocks (M3A: one flat array; each block holds a range of it).
    pub insts: Vec<Inst>,
    /// Call arguments of all calls (each call holds a range of it).
    pub operands: Vec<ValueId>,
    /// Stack slots (M3B): one fresh object per activation, contents undefined at entry.
    pub slots: Vec<Slot>,
}

/// A stack slot: `size` bytes aligned to `align` (a power of two, 1..=16).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Slot {
    pub size: u32,
    pub align: u32,
}

impl Func {
    /// The instructions of block `b` (by index).
    pub fn block_insts(&self, b: usize) -> &[Inst] {
        self.range(self.blocks[b].insts)
    }
    /// The instructions of a block of this function.
    pub fn insts_of(&self, b: &Block) -> &[Inst] {
        self.range(b.insts)
    }
    pub fn block_insts_mut(&mut self, b: usize) -> &mut [Inst] {
        let r = self.blocks[b].insts;
        &mut self.insts[r.start as usize..(r.start + r.len) as usize]
    }
    fn range(&self, r: InstRange) -> &[Inst] {
        &self.insts[r.start as usize..(r.start + r.len) as usize]
    }
    /// The argument values of a call. Panics if the range is out of bounds (the verifier
    /// rejects such a function).
    pub fn args(&self, a: Args) -> &[ValueId] {
        &self.operands[a.start as usize..(a.start + a.len) as usize]
    }
    /// The instructions of a block, or `None` if its range is out of bounds.
    pub fn get_insts(&self, b: &Block) -> Option<&[Inst]> {
        let s = b.insts.start as usize;
        self.insts.get(s..s + b.insts.len())
    }
    /// The arguments of a call, or `None` if the range is out of bounds.
    pub fn get_args(&self, a: Args) -> Option<&[ValueId]> {
        let s = a.start as usize;
        self.operands.get(s..s + a.len())
    }
    /// Append argument values to the operand buffer.
    pub fn push_args(&mut self, vals: &[ValueId]) -> Args {
        let start = u32::try_from(self.operands.len()).expect("operand buffer overflow");
        self.operands.extend_from_slice(vals);
        Args { start, len: vals.len() as u32 }
    }
    /// Number of instructions (terminators not included).
    pub fn inst_count(&self) -> usize {
        self.blocks.iter().map(|b| b.insts.len()).sum()
    }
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
    /// Alignment in bytes (a power of two): 1 for string data; `#load` data viewed as a
    /// slice of `T` is aligned to max(align_of(T), 16), as upstream (M7).
    pub align: u32,
}

/// A writable memory object that lives for the whole program (M3B). Its initial contents
/// are `init` (zero-extended to `size`; empty means all zero) with `relocs` applied.
#[derive(Clone, Debug, PartialEq)]
pub struct Static {
    pub name: String,
    pub size: u32,
    pub align: u32,
    pub init: Vec<u8>,
    /// `(offset, target)`: the 8 bytes at `offset` hold the target's address (+ addend).
    pub relocs: Vec<(u32, AddrOf)>,
    /// One instance per thread (M4: Mach-O thread-local variables): `StaticAddr` gives the
    /// current thread's instance. It has no link-time address, so no relocation may
    /// target it.
    pub thread_local: bool,
}

/// The target of a static relocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AddrOf {
    Data(DataId, u32),
    Static(StaticId, u32),
    Func(FuncId),
    /// A foreign function's address (M4).
    Extern(ExternId),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Module {
    pub name: String,
    pub funcs: Vec<Func>,
    pub externs: Vec<Extern>,
    pub globals: Vec<Global>,
    pub data: Vec<Data>,
    /// Writable statics (M3B).
    pub statics: Vec<Static>,
    /// Signatures of indirect calls (M4).
    pub sigs: Vec<Sig>,
}

impl Module {
    pub fn func_by_name(&self, name: &str) -> Option<FuncId> {
        self.funcs.iter().position(|f| f.name == name).map(|i| FuncId(i as u32))
    }
}

/// Incremental function builder used by the frontend's lowering pass.
/// The growth buffers of a [`FuncBuilder`], kept between functions (M6.5).
#[derive(Default)]
pub struct BuilderStore {
    locals: Vec<Ty>,
    value_types: Vec<Ty>,
    blocks: Vec<Block>,
    insts: Vec<Inst>,
    operands: Vec<ValueId>,
    slots: Vec<Slot>,
    pending: Vec<Option<Vec<Inst>>>,
    spare: Vec<Vec<Inst>>,
}

pub struct FuncBuilder {
    pub func: Func,
    current: Option<BlockId>,
    /// Instructions of blocks not yet terminated. `None` once a block is terminated.
    ///
    /// The common case is emitting one block from start to terminator: that block is the
    /// *tail*, and its instructions go straight to the end of the flat `func.insts`
    /// (`tail_start..`). Instructions for any other open block are kept in its pending
    /// vector and appended to `func.insts` when that block is terminated (if the tail is
    /// still open then, its instructions are first moved to its own pending vector).
    pending: Vec<Option<Vec<Inst>>>,
    tail: Option<(BlockId, usize)>,
    spare: Vec<Vec<Inst>>,
}

impl FuncBuilder {
    pub fn new(name: String, sig: Sig, linkage: Linkage) -> Self {
        Self::new_with(name, sig, linkage, BuilderStore::default())
    }

    /// [`FuncBuilder::new`] building in the buffers of `store` (M6.5): a frontend that
    /// lowers many functions passes the store [`FuncBuilder::finish_with`] gave back, so
    /// the buffers grow once instead of once per function.
    pub fn new_with(name: String, sig: Sig, linkage: Linkage, mut store: BuilderStore) -> Self {
        fn take<T>(v: &mut Vec<T>) -> Vec<T> {
            let mut w = std::mem::take(v);
            w.clear();
            w
        }
        let mut locals = std::mem::take(&mut store.locals);
        locals.clear();
        locals.extend(sig.params.iter().map(|p| p.ty));
        let value_types = take(&mut store.value_types);
        let blocks = take(&mut store.blocks);
        let insts = take(&mut store.insts);
        let operands = take(&mut store.operands);
        let slots = take(&mut store.slots);
        store.pending.clear();
        let mut b = FuncBuilder {
            func: Func { name, sig, linkage, locals, value_types, blocks, insts, operands, slots },
            current: None,
            pending: store.pending,
            tail: None,
            spare: store.spare,
        };
        let entry = b.new_block();
        b.switch_to(entry);
        b
    }

    pub fn new_local(&mut self, ty: Ty) -> LocalId {
        self.func.locals.push(ty);
        LocalId(self.func.locals.len() as u32 - 1)
    }

    /// A new stack slot of `size` bytes aligned to `align` (a power of two, 1..=16).
    pub fn new_slot(&mut self, size: u32, align: u32) -> SlotId {
        self.func.slots.push(Slot { size, align });
        SlotId(self.func.slots.len() as u32 - 1)
    }

    pub fn new_block(&mut self) -> BlockId {
        self.func.blocks.push(Block { insts: InstRange::default(), term: Term::Unreachable });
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
        self.func.inst_count()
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
        let inst = Inst { result, kind };
        match self.tail {
            Some((t, _)) if t == cur => self.func.insts.push(inst),
            None if self.pending[cur.index()].as_ref().unwrap().is_empty() => {
                self.tail = Some((cur, self.func.insts.len()));
                self.func.insts.push(inst);
            }
            _ => {
                let p = self.pending[cur.index()].as_mut().unwrap();
                if p.capacity() == 0
                    && let Some(v) = self.spare.pop()
                {
                    *p = v;
                }
                p.push(inst);
            }
        }
        result
    }

    pub fn ins(&mut self, kind: InstKind, ty: Ty) -> ValueId {
        self.push(kind, Some(ty)).unwrap()
    }

    pub fn ins_void(&mut self, kind: InstKind) {
        self.push(kind, None);
    }

    /// Emit `kind` (a call) with an optional result.
    pub fn call(&mut self, kind: InstKind, ret: Option<Ty>) -> Option<ValueId> {
        self.push(kind, ret)
    }

    /// Call a function of this module with the given arguments.
    pub fn call_func(&mut self, func: FuncId, args: &[ValueId], ret: Option<Ty>) -> Option<ValueId> {
        let args = self.func.push_args(args);
        self.push(InstKind::Call { func, args }, ret)
    }

    /// Call a foreign function; `args[fixed..]` are variadic arguments.
    pub fn call_indirect(&mut self, callee: ValueId, sig: SigId, args: &[ValueId], ret: Option<Ty>) -> Option<ValueId> {
        let args = self.func.push_args(args);
        self.push(InstKind::CallIndirect { callee, sig, args }, ret)
    }

    pub fn call_extern(&mut self, ext: ExternId, args: &[ValueId], fixed: usize, ret: Option<Ty>) -> Option<ValueId> {
        let args = self.func.push_args(args);
        self.push(InstKind::CallExtern { ext, args, fixed: fixed as u32 }, ret)
    }

    fn seal(&mut self, b: usize, term: Term) {
        let mut v = self.pending[b].take().unwrap();
        let start = match self.tail {
            Some((t, start)) if t.index() == b => {
                // The tail block: its instructions are already in place (and the pending
                // vector is empty, since a block only becomes the tail while it is).
                self.tail = None;
                start
            }
            tail => {
                if let Some((t, start)) = tail {
                    // Another block is the open tail: move its instructions out of the way.
                    let moved: Vec<Inst> = self.func.insts.drain(start..).collect();
                    let p = self.pending[t.index()].as_mut().unwrap();
                    debug_assert!(p.is_empty());
                    *p = moved;
                    self.tail = None;
                }
                let start = self.func.insts.len();
                self.func.insts.append(&mut v);
                start
            }
        };
        let start32 = u32::try_from(start).expect("instruction count overflow");
        self.func.blocks[b] = Block { insts: InstRange { start: start32, len: (self.func.insts.len() - start) as u32 }, term };
        if v.capacity() > 0 {
            self.spare.push(v);
        }
    }

    /// Terminate the current block returning several values (`Term::RetN`).
    pub fn ret_n(&mut self, vals: &[ValueId]) {
        let a = self.func.push_args(vals);
        self.terminate(Term::RetN(a));
    }

    pub fn terminate(&mut self, term: Term) {
        let cur = self.current.take().expect("terminating a terminated block");
        self.seal(cur.index(), term);
    }

    pub fn finish(mut self) -> Func {
        self.seal_all();
        self.func
    }

    /// Finish the function as a copy with exactly sized vectors, and give back the
    /// builder's buffers for the next [`FuncBuilder::new_with`] (M6.5).
    pub fn finish_with(mut self) -> (Func, BuilderStore) {
        self.seal_all();
        let (name, sig) = (std::mem::take(&mut self.func.name), std::mem::take(&mut self.func.sig));
        let f = &self.func;
        let func = Func {
            name,
            sig,
            linkage: f.linkage,
            locals: f.locals.clone(),
            value_types: f.value_types.clone(),
            blocks: f.blocks.clone(),
            insts: f.insts.clone(),
            operands: f.operands.clone(),
            slots: f.slots.clone(),
        };
        let store = BuilderStore {
            locals: self.func.locals,
            value_types: self.func.value_types,
            blocks: self.func.blocks,
            insts: self.func.insts,
            operands: self.func.operands,
            slots: self.func.slots,
            pending: self.pending,
            spare: self.spare,
        };
        (func, store)
    }

    fn seal_all(&mut self) {
        for i in 0..self.pending.len() {
            if self.pending[i].is_some() {
                // Blocks never terminated by the frontend are unreachable.
                self.seal(i, Term::Unreachable);
            }
        }
    }
}
