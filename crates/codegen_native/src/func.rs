//! Per-function code generation: instruction selection, register assignment and encoding
//! in one forward pass over each block, followed by frame construction and branch fixups.
//!
//! # Register model
//! * OIR values are block-local, so values are assigned registers by a linear scan inside
//!   each block (last uses are computed by a cheap per-block pre-pass). A value that is live
//!   across a call gets a callee-saved register; when the pool is empty the value is
//!   spilled to a stack slot. No graph colouring, no global liveness.
//! * Locals (the only cross-block storage) have a *home*: a register for the hottest
//!   locals (use counts weighted by loop depth from back edges), a stack slot otherwise.
//!   A `LocalGet` whose local is not overwritten before the value's last use is an alias
//!   of the home (no copy); a value whose only use is a following `LocalSet` is computed
//!   directly into the local's home (`i = i + 1` becomes `add x19, x19, #1`).
//! * `Mode::Baseline` disables all of that: every value and every local lives in a stack
//!   slot, operands are loaded into scratch registers and results stored back. It is the
//!   simple reference the allocator is tested and measured against.
//! * Narrow integers (i8/i16/i32) live in 32- or 64-bit registers with unspecified upper
//!   bits; they are extended exactly where the upper bits matter (division, right shifts,
//!   comparisons, conversions, ABI boundaries that require it).
//! * A value whose only use is a register argument of a call (with no other call in
//!   between) or the returned value is computed directly into its ABI register.
//! * Every multi-instruction sequence writes its destination register only in its final
//!   instruction, so a destination may share a register with any operand.
//!
//! Reserved registers: x16, x17, x15 (scratch), x8 (address temporary), v29–v31 (FP
//! scratch), x29 (frame pointer), x30 (link), x18 (platform, never touched).

use crate::enc::{self, Bfm, Cond, Csel, Fcvt, Fop2, Fsz, Idx, Logic, Ls, Lse, Mem, MovW, Op2, Rt, Shift, Sz, V, V3, Vsz, X};
use oir::{AtomicOrder, BinOp, CastOp, Ext, FloatCC, Func, InstKind, IntCC, Lanes, Module, RmwOp, Sig, Term, Ty, UnOp, ValueId, VecCC, VecOp, VecUn};

const S0: X = X::R(16);
const S1: X = X::R(17);
const S2: X = X::R(15);
const AT: X = X::R(8);
const F0: V = V(31);
const F1: V = V(30);
/// The third SIMD&FP scratch register (M7.5: vector selects and min/max).
const F2: V = V(29);
const FP: X = X::R(29);
const LR: X = X::R(30);

const G_CALLER: u32 = 0b111_1110_0000_0000; // x9..x14
const G_CALLEE: u32 = 0x1ff8_0000; // x19..x28
const F_CALLER: u32 = 0x1fff_0000; // v16..v28
const F_CALLEE: u32 = 0x0000_ff00; // v8..v15

/// What a call instruction calls.
#[derive(Clone, Copy)]
enum Target {
    Sym(Sym),
    Reg(ValueId),
}

/// Register-assignment strategy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Stack homes for everything; the testing and measurement baseline.
    Baseline,
    /// Block-local linear scan, register homes for hot locals, coalescing, fused branches.
    Fast,
}

/// A symbol a relocation refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sym {
    Func(u32),
    Extern(u32),
    Global(u32),
    Data(u32),
    Static(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelocKind {
    Branch26,
    Page21,
    PageOff12,
    /// ADRP of a symbol's GOT entry (M4: foreign function addresses).
    GotPage21,
    /// LDR (unsigned offset) of a symbol's GOT entry.
    GotPageOff12,
    /// ADRP of a thread-local variable's descriptor (M4).
    TlvPage21,
    /// LDR (unsigned offset) of a thread-local variable's descriptor.
    TlvPageOff12,
}

pub struct FuncCode {
    pub words: Vec<u32>,
    /// (byte offset in the function, kind, target)
    pub relocs: Vec<(u32, RelocKind, Sym)>,
    /// Compact unwind encoding (frame-based).
    pub unwind: u32,
    /// Values moved from a register to a stack slot by eviction (statistics).
    pub evictions: u32,
}

/// Check that every relocation sits on the instruction kind it patches, with a zero
/// immediate (the linker adds the target address; Mach-O arm64 has no embedded addends):
/// BL for `Branch26`, ADRP for `Page21`, and ADD (immediate) or an unsigned-offset load or
/// store for `PageOff12`. A violation is a backend bug; it is reported as an error instead
/// of producing an object the linker would reject or mis-link (M3A).
fn check_relocs(words: &[u32], relocs: &[(u32, RelocKind, Sym)]) -> Result<(), String> {
    for &(off, kind, _) in relocs {
        let w = words.get(off as usize / 4).copied().unwrap_or(0);
        let ok = match kind {
            RelocKind::Branch26 => w == 0x9400_0000,
            RelocKind::Page21 | RelocKind::GotPage21 | RelocKind::TlvPage21 => w & 0xffff_ffe0 == 0x9000_0000,
            RelocKind::GotPageOff12 | RelocKind::TlvPageOff12 => w & 0xffc0_0000 == 0xf940_0000 && (w >> 10) & 0xfff == 0,
            RelocKind::PageOff12 => {
                let add = w & 0xffc0_0000 == 0x9100_0000;
                let ldst = w & 0x3b00_0000 == 0x3900_0000;
                (add || ldst) && (w >> 10) & 0xfff == 0
            }
        };
        if !ok {
            return Err(format!("internal error: {kind:?} relocation at +{off:#x} on instruction {w:#010x}"));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Loc {
    Unset,
    G(u8),
    F(u8),
    /// Byte offset from sp.
    Slot(u32),
    IConst(u64),
    /// f64 bits of the value.
    FConst(u64),
    /// The address sp + offset (a stack slot or a constant offset into one), recomputed at
    /// each use instead of occupying a register (Fast mode).
    Addr(u32),
}

#[derive(Clone, Copy, Debug)]
enum Label {
    Block(u32),
    Epilogue,
    Trap,
}

#[derive(Clone, Copy, Debug)]
enum BrKind {
    B,
    Cond(Cond),
    Cbz(Sz, X),
}

fn sz(t: Ty) -> Sz {
    if t.bits() <= 32 { Sz::W } else { Sz::X }
}
fn fsz(t: Ty) -> Fsz {
    if t == Ty::F32 { Fsz::S } else { Fsz::D }
}
fn align(x: u32, a: u32) -> u32 {
    x.div_ceil(a) * a
}
fn mem_of(t: Ty) -> Mem {
    match t {
        Ty::I8 => Mem::B,
        Ty::I16 => Mem::H,
        Ty::I32 => Mem::W,
        Ty::I64 | Ty::Ptr => Mem::X,
        Ty::F32 => Mem::S,
        Ty::F64 => Mem::D,
        Ty::V128 => Mem::Q,
    }
}

/// The lane size of a 128-bit vector instruction for these lanes (M7.5).
fn vsz(l: Lanes) -> Vsz {
    match l.lane().bits() {
        8 => Vsz::B,
        16 => Vsz::H,
        32 => Vsz::S,
        _ => Vsz::D,
    }
}
fn mask(bits: u32) -> u64 {
    if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 }
}
fn sext_bits(v: u64, bits: u32) -> i64 {
    if bits >= 64 { v as i64 } else { ((v << (64 - bits)) as i64) >> (64 - bits) }
}

fn operands(fun: &Func, k: &InstKind, mut f: impl FnMut(ValueId)) {
    match k {
        InstKind::LocalSet(_, v) | InstKind::GlobalSet(_, v) => f(*v),
        InstKind::Bin { a, b, .. } | InstKind::Icmp { a, b, .. } | InstKind::Fcmp { a, b, .. } => {
            f(*a);
            f(*b)
        }
        InstKind::Un { a, .. } | InstKind::Cast { a, .. } => f(*a),
        InstKind::Call { args, .. } | InstKind::CallExtern { args, .. } => fun.args(*args).iter().for_each(|v| f(*v)),
        InstKind::CallIndirect { callee, args, .. } => {
            fun.args(*args).iter().for_each(|v| f(*v));
            f(*callee)
        }
        InstKind::PtrAdd { ptr, idx, .. } => {
            f(*ptr);
            if let Some(i) = idx {
                f(*i);
            }
        }
        InstKind::Load { ptr, .. } => f(*ptr),
        InstKind::Store { ptr, val, .. } => {
            f(*ptr);
            f(*val);
        }
        InstKind::MemCopy { dst, src, .. } => {
            f(*dst);
            f(*src);
        }
        InstKind::MemZero { dst, .. } => f(*dst),
        InstKind::AtomicLoad { ptr, .. } => f(*ptr),
        InstKind::AtomicStore { ptr, val, .. } | InstKind::AtomicRmw { ptr, val, .. } => {
            f(*ptr);
            f(*val)
        }
        InstKind::AtomicCas { ptr, expected, new, .. } => {
            f(*ptr);
            f(*expected);
            f(*new)
        }
        InstKind::BoundsCheck { idx, len } => {
            f(*idx);
            f(*len);
        }
        InstKind::SliceCheck { lo, hi, len } => {
            f(*lo);
            f(*hi);
            f(*len);
        }
        InstKind::Alloca { size, .. } => f(*size),
        InstKind::VBin { a, b, .. } | InstKind::VCmp { a, b, .. } => {
            f(*a);
            f(*b)
        }
        InstKind::VUn { a, .. } | InstKind::VSplat { a, .. } => f(*a),
        InstKind::VInsert { v, a, .. } => {
            f(*v);
            f(*a)
        }
        InstKind::VSelect { mask, a, b } => {
            f(*mask);
            f(*a);
            f(*b)
        }
        InstKind::Iconst { .. }
        | InstKind::Fconst { .. }
        | InstKind::LocalGet(_)
        | InstKind::GlobalGet(_)
        | InstKind::DataAddr(_)
        | InstKind::SlotAddr(_)
        | InstKind::StaticAddr(_)
        | InstKind::FuncAddr(_)
        | InstKind::ExternAddr(_)
        | InstKind::Fence { .. }
        | InstKind::SpinHint
        | InstKind::ReadCycleCounter { .. }
        | InstKind::CallResult { .. } => {}
    }
}
fn is_call(k: &InstKind) -> bool {
    matches!(k, InstKind::Call { .. } | InstKind::CallExtern { .. } | InstKind::CallIndirect { .. })
}

/// Whether a home is a caller-saved register (clobbered by calls).
fn caller_saved(h: Loc) -> bool {
    match h {
        Loc::G(r) => G_CALLER & (1 << r) != 0,
        Loc::F(r) => F_CALLER & (1 << r) != 0,
        _ => false,
    }
}

/// The address of a thread-local static: a call of the variable's thunk.
fn is_tls_addr(m: &Module, k: &InstKind) -> bool {
    matches!(k, InstKind::StaticAddr(st) if m.statics[st.index()].thread_local)
}

/// Where each argument of a call (or parameter of a function) is passed.
#[derive(Clone, Copy, Debug)]
enum ArgLoc {
    G(u8),
    F(u8),
    /// Byte offset in the outgoing (or incoming) stack-argument area, natural width.
    Stack(u32),
    /// Variadic: 8-byte stack slot.
    VarStack(u32),
}

/// Apple arm64 argument assignment: x0–x7 / v0–v7, then the stack with natural size and
/// alignment; variadic arguments always on the stack in 8-byte slots.
/// Writes one location per argument into `out` (cleared first, reused across calls) and
/// returns the size of the stack-argument area.
/// An indirect result address (`Sig::sret`) is passed in x8 (`ArgLoc::G(8)`) and does not
/// consume a parameter register.
fn assign_args_into(sig: &Sig, arg_tys: &[Ty], fixed: usize, out: &mut Vec<ArgLoc>) -> u32 {
    let params = &sig.params[..];
    out.clear();
    let (mut ngrn, mut nsrn, mut stack) = (0u8, 0u8, 0u32);
    for (k, &t) in arg_tys.iter().enumerate() {
        if k == 0 && sig.sret {
            out.push(ArgLoc::G(8));
            continue;
        }
        if k >= fixed {
            let off = align(stack, 8);
            out.push(ArgLoc::VarStack(off));
            stack = off + 8;
            continue;
        }
        let t = params.get(k).map(|p| p.ty).unwrap_or(t);
        if t.is_simd_reg() && nsrn < 8 {
            out.push(ArgLoc::F(nsrn));
            nsrn += 1;
        } else if !t.is_simd_reg() && ngrn < 8 {
            out.push(ArgLoc::G(ngrn));
            ngrn += 1;
        } else {
            let size = t.bits() / 8;
            let off = align(stack, size);
            out.push(ArgLoc::Stack(off));
            stack = off + size;
        }
    }
    stack
}

/// Where a parameter of `sig` is passed: a general (`float == false`) or SIMD/FP register,
/// or a byte offset in the stack-argument area (M7.5: exposed so the frontend's filler
/// placement, `vili::abi`, can be checked against this assignment).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamLoc {
    Reg { float: bool, n: u8 },
    Stack(u32),
}

/// The location of each parameter of `sig` (non-variadic), as [`assign_args_into`] assigns
/// them; an indirect result address (x8) is `Reg { float: false, n: 8 }`.
pub fn param_locations(sig: &Sig) -> Vec<ParamLoc> {
    let tys: Vec<Ty> = sig.params.iter().map(|p| p.ty).collect();
    let mut out = Vec::new();
    assign_args_into(sig, &tys, tys.len(), &mut out);
    out.into_iter()
        .map(|l| match l {
            ArgLoc::G(n) => ParamLoc::Reg { float: false, n },
            ArgLoc::F(n) => ParamLoc::Reg { float: true, n },
            ArgLoc::Stack(o) | ArgLoc::VarStack(o) => ParamLoc::Stack(o),
        })
        .collect()
}

struct Cg<'a> {
    m: &'a Module,
    f: &'a Func,
    mode: Mode,
    code: Vec<u32>,
    err: Option<String>,
    relocs: Vec<(u32, RelocKind, Sym)>,
    fixups: Vec<(usize, Label, BrKind)>,
    block_pos: Vec<u32>,
    trap_used: bool,
    /// Far-branch layout (M6 branch relaxation): each conditional branch to a label is
    /// emitted as the inverted condition over an unconditional `b` (±128 MiB).
    far: bool,

    // frame
    outgoing: u32,
    /// The base register of stack slots: sp, or x28 (a copy of sp after the prologue) in a
    /// function with `alloca`, which moves sp (M7).
    fb: X,
    home: Vec<Loc>,
    /// sp offset of each stack slot (memory object) of the function.
    slot_off: Vec<u32>,
    /// Whether the function takes the address of each slot.
    slot_used: Vec<bool>,
    slot_top: u32,
    slot_max: u32,
    free_slots: Vec<u32>,
    /// Free 16-byte (16-aligned) spill slots for `V128` values (M7.5).
    free_slots16: Vec<u32>,
    used_callee_g: u32,
    used_callee_f: u32,
    pool_g: u32,
    pool_f: u32,
    free_g: u32,
    free_f: u32,

    // per value (function-wide ids, filled per block)
    loc: Vec<Loc>,
    owned: Vec<bool>,
    uses: Vec<u32>,
    last_use: Vec<u32>,
    def_pos: Vec<u32>,
    crosses: Vec<bool>,
    alias_ok: Vec<bool>,
    coalesce: Vec<Option<u32>>,
    /// ABI register a value should be computed into (call argument or return value).
    hint: Vec<Option<Loc>>,

    // eviction (Fast mode; M3A)
    /// The value held by each pool register; valid while the register is allocated.
    holder_g: [u32; 32],
    holder_f: [u32; 32],
    cur_block: usize,
    /// Per-block use positions, built on the block's first eviction: the uses of value `v`
    /// are `use_pos[use_off[v]..use_off[v] + uses[v]]`, in increasing order.
    nu_built: bool,
    use_off: Vec<u32>,
    use_pos: Vec<u32>,
    /// Number of evictions (statistics for tests).
    evictions: u32,

    // per local scratch, generation-tagged
    gen_: u32,
    tag_a: Vec<(u32, u32)>,
    tag_b: Vec<(u32, u32)>,
    alias_until: Vec<(u32, u32)>,

    // per block / per call scratch
    calls: Vec<u32>,
    tys: Vec<Ty>,
    locs: Vec<ArgLoc>,
    ops: Vec<ValueId>,
    /// Result types and registers of the last call (`CallResult` reads them).
    call_rets: Vec<(Ty, u8)>,
}

/// Buffers carried from one function to the next, so compiling a module allocates per
/// module rather than per function (M3A). After each function, a buffer whose capacity
/// exceeds [`RETAIN`] elements is released, so one very large function does not keep its
/// memory for the rest of the module.
#[derive(Default)]
pub struct Scratch {
    /// Use the far-branch layout for every function (a testing hook: the
    /// `VILI_NATIVE_FAR_BRANCHES` environment variable sets it).
    pub force_far: bool,
    /// Share local homes in every function, not only under register pressure (a testing
    /// hook, M6.5: the `VILI_NATIVE_SHARE_HOMES` environment variable sets it).
    pub force_share: bool,
    code: Vec<u32>,
    relocs: Vec<(u32, RelocKind, Sym)>,
    fixups: Vec<(usize, Label, BrKind)>,
    block_pos: Vec<u32>,
    home: Vec<Loc>,
    slot_off: Vec<u32>,
    slot_used: Vec<bool>,
    free_slots: Vec<u32>,
    loc: Vec<Loc>,
    owned: Vec<bool>,
    uses: Vec<u32>,
    last_use: Vec<u32>,
    def_pos: Vec<u32>,
    crosses: Vec<bool>,
    alias_ok: Vec<bool>,
    coalesce: Vec<Option<u32>>,
    hint: Vec<Option<Loc>>,
    use_off: Vec<u32>,
    use_pos: Vec<u32>,
    tag_a: Vec<(u32, u32)>,
    tag_b: Vec<(u32, u32)>,
    alias_until: Vec<(u32, u32)>,
    calls: Vec<u32>,
    tys: Vec<Ty>,
    locs: Vec<ArgLoc>,
    ops: Vec<ValueId>,
    depth: Vec<u32>,
    weight: Vec<u64>,
    order: Vec<usize>,
    read_first: Vec<bool>,
    read_first_da: Vec<bool>,
    written: Vec<bool>,
    da: oir::opt::DaScratch,
    da_gen: Vec<u64>,
    da_out: Vec<u64>,
    da_cur: Vec<u64>,
    lv_kill: Vec<u64>,
    lv_across: Vec<u64>,
    wstamp: Vec<u32>,
    crossing: Vec<bool>,
    lv_rows: Vec<u64>,
    lv_live: Vec<u64>,
    src_local: Vec<u32>,
    pend: Vec<(u32, u32, bool)>,
    grp_home: Vec<Loc>,
    grp_bits: Vec<u64>,
    layout: Vec<u32>,
    words: Vec<u32>,
    out_relocs: Vec<(u32, RelocKind, Sym)>,
    pro: Vec<u32>,
    epi: Vec<u32>,
}

impl Scratch {
    /// Take back a function's output buffers once it has been written to the object.
    pub fn recycle(&mut self, c: FuncCode) {
        give(&mut self.words, c.words);
        give(&mut self.out_relocs, c.relocs);
    }
}

/// Stack frames must stay below 16 MiB: slots are addressed as sp + (imm12 << 12) + imm12.
const FRAME_LIMIT: u32 = 1 << 24;

/// Retained capacity bound per scratch buffer, in elements.
pub const RETAIN: usize = 1 << 16;

/// Largest `MemCopy`/`MemZero` emitted as straight-line code.
const INLINE_MEM: u32 = 128;

/// Take a scratch buffer, cleared and filled with `n` copies of `x`.
fn reuse<T: Clone>(v: &mut Vec<T>, n: usize, x: T) -> Vec<T> {
    let mut v = std::mem::take(v);
    v.clear();
    v.resize(n, x);
    v
}

/// Give a buffer back to the scratch, dropping it if it grew beyond [`RETAIN`].
fn give<T>(slot: &mut Vec<T>, v: Vec<T>) {
    if v.capacity() <= RETAIN {
        *slot = v;
    }
}

impl<'a> Cg<'a> {
    fn e(&mut self, r: Result<u32, enc::EncError>) {
        match r {
            Ok(w) => self.code.push(w),
            Err(e) => {
                if self.err.is_none() {
                    self.err = Some(format!("{}: internal error: {e}", self.f.name));
                }
                self.code.push(enc::NOP);
            }
        }
    }
    fn bug(&mut self, msg: &str) {
        if self.err.is_none() {
            self.err = Some(format!("{}: internal error: {msg}", self.f.name));
        }
    }
    fn ty(&self, v: ValueId) -> Ty {
        self.f.value_types[v.index()]
    }
    fn reloc(&mut self, kind: RelocKind, sym: Sym) {
        self.relocs.push((self.code.len() as u32 * 4, kind, sym));
    }
    fn branch(&mut self, label: Label, kind: BrKind) {
        if let Label::Trap = label {
            self.trap_used = true;
        }
        let kind = match (self.far, kind) {
            (true, BrKind::Cond(c)) => {
                self.e(enc::b_cond(c.invert(), 8));
                BrKind::B
            }
            (true, BrKind::Cbz(sz, r)) => {
                self.e(enc::cbnz(sz, r, 8));
                BrKind::B
            }
            (_, k) => k,
        };
        self.fixups.push((self.code.len(), label, kind));
        self.code.push(0);
    }

    // ------------------------------------------------------------ moves and memory

    fn mov_imm(&mut self, sz: Sz, rd: X, imm: u64) {
        let nh = if sz == Sz::W { 2 } else { 4 };
        let imm = imm & mask(nh * 16);
        let half = |i: u32| ((imm >> (16 * i)) & 0xffff) as u32;
        let zeros = (0..nh).filter(|&i| half(i) == 0).count() as u32;
        let ones = (0..nh).filter(|&i| half(i) == 0xffff).count() as u32;
        if zeros == nh {
            return self.e(enc::movw(MovW::Movz, sz, rd, 0, 0));
        }
        if nh - zeros > 1 && nh - ones > 1 && enc::bitmask_imm(imm, sz).is_some() {
            return self.e(enc::logic_imm(Logic::Orr, sz, rd, X::Zr, imm));
        }
        let mut first = true;
        if ones > zeros {
            for i in 0..nh {
                if half(i) != 0xffff {
                    let op = if first { MovW::Movn } else { MovW::Movk };
                    let v = if first { !half(i) & 0xffff } else { half(i) };
                    self.e(enc::movw(op, sz, rd, v, i));
                    first = false;
                }
            }
            if first {
                self.e(enc::movw(MovW::Movn, sz, rd, 0, 0));
            }
        } else {
            for i in 0..nh {
                if half(i) != 0 {
                    let op = if first { MovW::Movz } else { MovW::Movk };
                    self.e(enc::movw(op, sz, rd, half(i), i));
                    first = false;
                }
            }
        }
    }

    fn mov_fimm(&mut self, f: Fsz, vd: V, value: f64) {
        if value.to_bits() == 0 {
            self.e(enc::fmov_from_gp(f, vd, X::Zr));
        } else if enc::fp_imm8(value).is_some() && (f == Fsz::D || (value as f32) as f64 == value) {
            self.e(enc::fmov_imm(f, vd, value));
        } else {
            let (s, bits) = match f {
                Fsz::S => (Sz::W, (value as f32).to_bits() as u64),
                Fsz::D => (Sz::X, value.to_bits()),
            };
            self.mov_imm(s, S0, bits);
            self.e(enc::fmov_from_gp(f, vd, S0));
        }
    }

    /// 8-byte load/store at sp + off.
    fn slot(&mut self, load: bool, rt: Rt, off: u32) {
        let op = match (load, rt) {
            (true, Rt::X(_)) => Ls::Ldr(Mem::X),
            (false, Rt::X(_)) => Ls::Str(Mem::X),
            (true, Rt::V(_)) => Ls::Ldr(Mem::D),
            (false, Rt::V(_)) => Ls::Str(Mem::D),
        };
        if off <= 32760 {
            self.e(enc::ls_uimm(op, rt, self.fb, off as i64));
        } else {
            self.e(enc::add_imm(Sz::X, AT, self.fb, off >> 12, true));
            self.e(enc::ls_uimm(op, rt, AT, (off & 0xfff) as i64));
        }
    }

    /// Load or store a value of type `t` at sp + off: 8 bytes, or 16 for a `V128` (M7.5).
    fn slot_t(&mut self, load: bool, rt: Rt, off: u32, t: Ty) {
        if t != Ty::V128 {
            return self.slot(load, rt, off);
        }
        let op = if load { Ls::Ldr(Mem::Q) } else { Ls::Str(Mem::Q) };
        if off <= 65520 && off.is_multiple_of(16) {
            self.e(enc::ls_uimm(op, rt, self.fb, off as i64));
        } else {
            self.e(enc::add_imm(Sz::X, AT, self.fb, off >> 12, true));
            self.e(enc::add_imm(Sz::X, AT, AT, off & 0xfff, false));
            self.e(enc::ls_uimm(op, rt, AT, 0));
        }
    }

    /// Copy a SIMD&FP value of type `t` between registers (all 128 bits of a `V128`).
    fn vmove(&mut self, t: Ty, rd: V, rs: V) {
        if rd == rs {
            return;
        }
        if t == Ty::V128 {
            self.e(enc::vmov(rd, rs));
        } else {
            self.e(enc::fmov_reg(fsz(t), rd, rs));
        }
    }

    fn mov_g(&mut self, t: Ty, rd: X, rs: X) {
        if rd != rs {
            self.e(enc::mov_reg(sz(t), rd, rs));
        }
    }

    /// `rd = rn + off` (64-bit, wrapping). `rn` may be SP and may equal `rd`; `rd` may not be
    /// SP, nor AT when |off| >= 2^24.
    fn add_off(&mut self, rd: X, rn: X, off: i64) {
        let a = off.unsigned_abs();
        if a < 1 << 24 {
            let neg = off < 0;
            let (hi, lo) = ((a >> 12) as u32, (a & 0xfff) as u32);
            let op = |rd, rn, imm, sh| if neg { enc::sub_imm(Sz::X, rd, rn, imm, sh) } else { enc::add_imm(Sz::X, rd, rn, imm, sh) };
            match (hi, lo) {
                (0, 0) if rd == rn => {}
                (0, 0) => self.e(enc::add_imm(Sz::X, rd, rn, 0, false)),
                (0, lo) => self.e(op(rd, rn, lo, false)),
                (hi, 0) => self.e(op(rd, rn, hi, true)),
                (hi, lo) => {
                    self.e(op(rd, rn, hi, true));
                    self.e(op(rd, rd, lo, false));
                }
            }
        } else {
            self.mov_imm(Sz::X, AT, off as u64);
            if rn == X::Sp {
                self.e(enc::add_imm(Sz::X, rd, X::Sp, 0, false));
                self.e(enc::add_reg(Sz::X, rd, rd, AT, Shift::Lsl, 0));
            } else {
                self.e(enc::add_reg(Sz::X, rd, rn, AT, Shift::Lsl, 0));
            }
        }
    }

    /// Load or store `rt` at `base + off` (any offset; `base` may be SP). Uses AT for
    /// offsets that no addressing mode encodes.
    fn mem(&mut self, op: Ls, rt: Rt, base: X, off: i64) {
        let size = match op {
            Ls::Str(m) | Ls::Ldr(m) | Ls::Ldrs(m, _) => m.bytes(),
        };
        if off >= 0 && off % size == 0 && off / size <= 4095 {
            self.e(enc::ls_uimm(op, rt, base, off));
        } else if (-256..=255).contains(&off) {
            self.e(enc::ls_simm9(op, rt, base, off));
        } else {
            if off.unsigned_abs() < 1 << 24 {
                self.add_off(AT, base, off);
            } else if base == X::Sp || base == self.fb {
                self.bug("far stack access"); // addr_of only folds directly encodable offsets
            } else {
                self.mov_imm(Sz::X, AT, off as u64);
                self.e(enc::add_reg(Sz::X, AT, base, AT, Shift::Lsl, 0));
            }
            self.e(enc::ls_uimm(op, rt, AT, 0));
        }
    }

    /// Base register and offset for an access of `size` bytes at `ptr + off`: SP itself when
    /// `ptr` is a stack address the access can encode directly, otherwise `ptr`'s register.
    fn addr_of(&mut self, ptr: ValueId, off: i64, size: i64, s: X) -> (X, i64) {
        if let Loc::Addr(a) = self.loc[ptr.index()] {
            let o = a as i64 + off;
            if (o >= 0 && o % size == 0 && o / size <= 4095) || (-256..=255).contains(&o) {
                return (self.fb, o);
            }
        }
        (self.use_g_nz(ptr, s), off)
    }

    /// A register holding `v` that this sequence may modify (copied to `s` if needed).
    fn own_g(&mut self, v: ValueId, s: X) -> X {
        let r = self.use_g_nz(v, s);
        if r != s {
            self.e(enc::mov_reg(Sz::X, s, r));
        }
        s
    }

    // ------------------------------------------------------------ operands

    /// The register holding integer value `v`, loading or materializing it into `s` if needed.
    fn use_g(&mut self, v: ValueId, s: X) -> X {
        match self.loc[v.index()] {
            Loc::G(r) => X::R(r),
            Loc::Slot(off) => {
                self.slot(true, Rt::X(s), off);
                s
            }
            Loc::IConst(0) => X::Zr,
            Loc::IConst(k) => {
                let t = self.ty(v);
                self.mov_imm(sz(t), s, k);
                s
            }
            Loc::Addr(off) => {
                self.add_off(s, self.fb, off as i64);
                s
            }
            l => {
                self.bug(&format!("integer operand {v} has location {l:?}"));
                s
            }
        }
    }
    /// As `use_g`, but never returns ZR (for SP-type operand fields).
    fn use_g_nz(&mut self, v: ValueId, s: X) -> X {
        match self.use_g(v, s) {
            X::Zr => {
                self.e(enc::movw(MovW::Movz, Sz::X, s, 0, 0));
                s
            }
            r => r,
        }
    }
    fn use_f(&mut self, v: ValueId, s: V) -> V {
        match self.loc[v.index()] {
            Loc::F(r) => V(r),
            Loc::Slot(off) => {
                let t = self.ty(v);
                self.slot_t(true, Rt::V(s), off, t);
                s
            }
            Loc::FConst(bits) => {
                let t = self.ty(v);
                self.mov_fimm(fsz(t), s, f64::from_bits(bits));
                s
            }
            l => {
                self.bug(&format!("float operand {v} has location {l:?}"));
                s
            }
        }
    }
    /// Extend the low `bits` of `src` into `s` (if narrower than 32 bits).
    fn ext32(&mut self, src: X, bits: u32, signed: bool, s: X) -> X {
        if bits >= 32 || src == X::Zr {
            return src;
        }
        if signed {
            self.e(enc::sxt(Sz::W, s, src, bits));
        } else {
            self.e(enc::uxt(s, src, bits));
        }
        s
    }
    /// Zero-extend the low `bits` (≤ 32) of `src` to 64 bits in `s`.
    fn zext64(&mut self, src: X, bits: u32, s: X) -> X {
        if src == X::Zr {
            return src;
        }
        if bits < 32 {
            self.e(enc::uxt(s, src, bits));
        } else {
            self.e(enc::mov_reg(Sz::W, s, src));
        }
        s
    }
    fn iconst_of(&self, v: ValueId) -> Option<u64> {
        if self.mode == Mode::Fast
            && let Loc::IConst(k) = self.loc[v.index()]
        {
            return Some(k);
        }
        None
    }

    // ------------------------------------------------------------ allocation

    fn new_slot(&mut self) -> u32 {
        if let Some(s) = self.free_slots.pop() {
            return s;
        }
        let s = self.slot_top;
        self.slot_top += 8;
        self.slot_max = self.slot_max.max(self.slot_top);
        s
    }
    /// A free 16-byte, 16-aligned spill slot (M7.5: `V128` values).
    fn new_slot16(&mut self) -> u32 {
        if let Some(s) = self.free_slots16.pop() {
            return s;
        }
        let s = align(self.slot_top, 16);
        self.slot_top = s + 16;
        self.slot_max = self.slot_max.max(self.slot_top);
        s
    }
    fn alloc(&mut self, i: usize, v: ValueId) -> Loc {
        if let Some(h) = self.hint[v.index()] {
            // x0–x7/v0–v7 are never in the pools; the hint's live range ends before any call.
            self.loc[v.index()] = h;
            self.owned[v.index()] = false;
            return h;
        }
        let float = self.ty(v).is_simd_reg();
        let cross = self.crosses[v.index()];
        // A `V128` (M7.5) lives in a caller-saved register or a 16-byte slot: AAPCS64
        // preserves only the low 64 bits of v8–v15 across calls.
        let vector = self.ty(v) == Ty::V128;
        if vector && (cross || self.mode == Mode::Baseline) {
            let loc = Loc::Slot(self.new_slot16());
            self.loc[v.index()] = loc;
            self.owned[v.index()] = true;
            return loc;
        }
        let (free, caller, callee) = if float { (self.free_f, F_CALLER, if vector { 0 } else { F_CALLEE }) } else { (self.free_g, G_CALLER, G_CALLEE) };
        let pick = |m: u32| if m == 0 { None } else { Some(m.trailing_zeros() as u8) };
        let mut r = if cross { pick(free & callee) } else { pick(free & caller).or_else(|| pick(free & callee)) };
        if r.is_none() && self.mode == Mode::Fast {
            r = self.evict(i, v, float, if cross { callee } else { caller | callee });
        }
        let loc = match r {
            Some(r) => {
                if float {
                    self.free_f &= !(1 << r);
                    self.holder_f[r as usize] = v.0;
                    if F_CALLEE & (1 << r) != 0 {
                        self.used_callee_f |= 1 << r;
                    }
                    Loc::F(r)
                } else {
                    self.free_g &= !(1 << r);
                    self.holder_g[r as usize] = v.0;
                    if G_CALLEE & (1 << r) != 0 {
                        self.used_callee_g |= 1 << r;
                    }
                    Loc::G(r)
                }
            }
            None if vector => Loc::Slot(self.new_slot16()),
            None => Loc::Slot(self.new_slot()),
        };
        self.loc[v.index()] = loc;
        self.owned[v.index()] = true;
        loc
    }
    /// Index the use positions of the current block (on its first eviction).
    fn build_next_use(&mut self) {
        let blk = &self.f.blocks[self.cur_block];
        let insts = self.f.insts_of(blk);
        self.use_pos.clear();
        // Offsets: each result's range starts where the previous one ends. `use_off` first
        // holds the range end; the reverse fill below moves it to the start.
        let mut end = 0u32;
        for inst in insts {
            if let Some(r) = inst.result {
                end += self.uses[r.index()];
                self.use_off[r.index()] = end;
            }
        }
        self.use_pos.resize(end as usize, 0);
        if let Term::Br { cond: v, .. } | Term::Ret(Some(v)) = blk.term {
            self.use_off[v.index()] -= 1;
            self.use_pos[self.use_off[v.index()] as usize] = insts.len() as u32;
        }
        if let Term::RetN(a) = blk.term {
            for v in self.f.args(a) {
                self.use_off[v.index()] -= 1;
                self.use_pos[self.use_off[v.index()] as usize] = insts.len() as u32;
            }
        }
        for (i, inst) in insts.iter().enumerate().rev() {
            let (use_off, use_pos) = (&mut self.use_off, &mut self.use_pos);
            operands(self.f, &inst.kind, |v| {
                use_off[v.index()] -= 1;
                use_pos[use_off[v.index()] as usize] = i as u32;
            });
        }
        self.nu_built = true;
    }
    /// `(used at i, next use after i)` of a value in the current block.
    fn next_use(&self, v: u32, i: u32) -> (bool, u32) {
        let o = self.use_off[v as usize] as usize;
        let ps = &self.use_pos[o..o + self.uses[v as usize] as usize];
        let k = ps.partition_point(|&p| p < i);
        let now = k < ps.len() && ps[k] == i;
        let k = k + now as usize;
        (now, ps.get(k).copied().unwrap_or(u32::MAX))
    }
    /// The pools are exhausted at instruction `i`: free a register in `mask` for `v` by
    /// moving the value whose next use is furthest away to a stack slot, if that use is
    /// later than `v`'s first use; otherwise `v` itself goes to a slot (`None`).
    ///
    /// The victim is never an operand of instruction `i` (so no register the instruction
    /// has already read is reused), and an evicted value stays in its slot for the rest of
    /// its life (no reloads into registers). The store is emitted before the instruction
    /// writes its destination; it addresses the slot from the frame base (sp, or x28 in a
    /// function with `alloca`) directly (offsets beyond the
    /// scaled 12-bit range would need AT, which an instruction may be using, so eviction
    /// is not attempted there).
    fn evict(&mut self, i: usize, v: ValueId, float: bool, mask: u32) -> Option<u8> {
        let i = i as u32;
        let occupied = if float { self.pool_f & !self.free_f } else { self.pool_g & !self.free_g } & mask;
        if occupied == 0 {
            return None;
        }
        if !self.nu_built {
            self.build_next_use();
        }
        let (_, first) = self.next_use(v.0, i);
        let mut best: Option<(u32, u8, u32)> = None; // (next use, register, value)
        let mut m = occupied;
        while m != 0 {
            let r = m.trailing_zeros() as u8;
            m &= m - 1;
            let w = if float { self.holder_f[r as usize] } else { self.holder_g[r as usize] };
            let (now, next) = self.next_use(w, i);
            if !now && best.is_none_or(|(b, _, _)| next > b) {
                best = Some((next, r, w));
            }
        }
        let (next, r, w) = best?;
        if next <= first {
            return None;
        }
        let wt = self.f.value_types[w as usize];
        let off = if wt == Ty::V128 { self.new_slot16() } else { self.new_slot() };
        if off > 32760 {
            if wt == Ty::V128 {
                self.free_slots16.push(off);
            } else {
                self.free_slots.push(off);
            }
            return None;
        }
        if float {
            self.slot_t(false, Rt::V(V(r)), off, wt);
            self.free_f |= 1 << r;
        } else {
            self.slot(false, Rt::X(X::R(r)), off);
            self.free_g |= 1 << r;
        }
        self.loc[w as usize] = Loc::Slot(off);
        self.evictions += 1;
        Some(r)
    }
    fn release(&mut self, v: ValueId) {
        if !self.owned[v.index()] {
            return;
        }
        self.owned[v.index()] = false;
        match self.loc[v.index()] {
            Loc::G(r) => self.free_g |= 1 << r,
            Loc::F(r) => self.free_f |= 1 << r,
            Loc::Slot(s) if self.ty(v) == Ty::V128 => self.free_slots16.push(s),
            Loc::Slot(s) => self.free_slots.push(s),
            _ => {}
        }
    }
    fn release_dying(&mut self, i: usize, vs: &[ValueId]) {
        for &v in vs {
            if self.last_use[v.index()] == i as u32 {
                self.release(v);
            }
        }
    }

    /// Choose the destination for the result of instruction `i`: the coalesced local home,
    /// an allocated register or a slot (computed in the scratch register, stored by `fin`).
    fn dest(&mut self, i: usize, v: ValueId) -> Loc {
        if let Some(l) = self.coalesce[v.index()] {
            let (g, until) = self.alias_until[l as usize];
            let live_alias = g == self.gen_ && until > i as u32;
            if !live_alias {
                let h = self.home[l as usize];
                self.loc[v.index()] = h;
                self.owned[v.index()] = false;
                return h;
            }
            self.coalesce[v.index()] = None;
        }
        self.alloc(i, v)
    }
    fn dst_g(&mut self, i: usize, v: ValueId) -> X {
        match self.dest(i, v) {
            Loc::G(r) => X::R(r),
            _ => S0,
        }
    }
    fn dst_f(&mut self, i: usize, v: ValueId) -> V {
        match self.dest(i, v) {
            Loc::F(r) => V(r),
            _ => F0,
        }
    }
    /// Store the scratch result of `v` if its location is a slot.
    fn fin(&mut self, v: ValueId) {
        if let Loc::Slot(off) = self.loc[v.index()] {
            let t = self.ty(v);
            if t.is_simd_reg() {
                self.slot_t(false, Rt::V(F0), off, t);
            } else {
                self.slot(false, Rt::X(S0), off);
            }
        }
    }

    // ------------------------------------------------------------ per-block analysis

    fn prepass(&mut self, bi: usize) -> Option<usize> {
        self.gen_ += 1;
        let mut calls = std::mem::take(&mut self.calls);
        calls.clear();
        let fused = self.prepass_with(bi, &mut calls);
        self.calls = calls;
        fused
    }

    fn prepass_with(&mut self, bi: usize, calls: &mut Vec<u32>) -> Option<usize> {
        let blk = &self.f.blocks[bi];
        let insts = self.f.insts_of(blk);
        let n = insts.len();
        let gen_ = self.gen_;
        for (i, inst) in insts.iter().enumerate() {
            let i = i as u32;
            operands(self.f, &inst.kind, |v| {
                self.uses[v.index()] += 1;
                self.last_use[v.index()] = i;
            });
            if let Some(r) = inst.result {
                self.def_pos[r.index()] = i;
                self.uses[r.index()] = 0;
                self.last_use[r.index()] = i;
                self.coalesce[r.index()] = None;
                self.hint[r.index()] = None;
                self.owned[r.index()] = false;
            }
            if is_call(&inst.kind) || is_tls_addr(self.m, &inst.kind) {
                calls.push(i);
            }
        }
        match &blk.term {
            Term::Br { cond: v, .. } | Term::Ret(Some(v)) => {
                self.uses[v.index()] += 1;
                self.last_use[v.index()] = n as u32;
            }
            Term::RetN(a) => {
                for v in self.f.args(*a) {
                    self.uses[v.index()] += 1;
                    self.last_use[v.index()] = n as u32;
                }
            }
            _ => {}
        }
        // A value crosses a call if a call lies strictly between its definition and last use.
        for inst in insts {
            if let Some(r) = inst.result {
                let (d, u) = (self.def_pos[r.index()], self.last_use[r.index()]);
                let k = calls.partition_point(|&c| c <= d);
                self.crosses[r.index()] = k < calls.len() && calls[k] < u;
            }
        }
        if self.mode == Mode::Baseline {
            return None;
        }
        // ABI register hints: single-use call arguments and returned values, with no call
        // between the definition and that use.
        for (c, inst) in insts.iter().enumerate() {
            let (sig, args, fixed) = match &inst.kind {
                InstKind::Call { func, args } => {
                    let args = self.f.args(*args);
                    (&self.m.funcs[func.index()].sig, args, args.len())
                }
                InstKind::CallExtern { ext, args, fixed } => {
                    let x = &self.m.externs[ext.index()];
                    let args = self.f.args(*args);
                    (&x.sig, args, if x.variadic { *fixed as usize } else { args.len() })
                }
                InstKind::CallIndirect { sig, args, .. } => {
                    let args = self.f.args(*args);
                    (&self.m.sigs[sig.index()], args, args.len())
                }
                _ => continue,
            };
            self.tys.clear();
            self.tys.extend(args.iter().map(|a| self.f.value_types[a.index()]));
            assign_args_into(sig, &self.tys, fixed, &mut self.locs);
            for (&a, al) in args.iter().zip(&self.locs) {
                if self.uses[a.index()] != 1 || self.crosses[a.index()] {
                    continue;
                }
                let d = self.def_pos[a.index()];
                // The results of a multi-result call are read from x0../v0.. one after the
                // other: a value defined there must not be placed in an argument register
                // that still holds a later result.
                if reads_call_results(self.m, &insts[d as usize].kind) {
                    continue;
                }
                let k = calls.partition_point(|&x| x <= d);
                if k < calls.len() && (calls[k] as usize) < c {
                    continue;
                }
                self.hint[a.index()] = match *al {
                    ArgLoc::G(n) if n < 8 => Some(Loc::G(n)),
                    ArgLoc::F(n) => Some(Loc::F(n)),
                    _ => None,
                };
            }
        }
        if let Term::Ret(Some(v)) = blk.term
            && self.uses[v.index()] == 1
            && calls.last().is_none_or(|&c| c <= self.def_pos[v.index()])
            && !reads_call_results(self.m, &insts[self.def_pos[v.index()] as usize].kind)
        {
            self.hint[v.index()] = Some(if self.ty(v).is_simd_reg() { Loc::F(0) } else { Loc::G(0) });
        }
        // Coalescing candidates (forward scan): a value used only by `LocalSet(l, v)` with no
        // read or write of `l` between its definition and that set.
        for (q, inst) in insts.iter().enumerate() {
            match inst.kind {
                InstKind::LocalGet(l) => self.tag_a[l.index()] = (gen_, q as u32),
                InstKind::LocalSet(l, w) => {
                    let d = self.def_pos[w.index()];
                    let def_kind = &insts[d as usize].kind;
                    let before = |t: (u32, u32)| t.0 != gen_ || t.1 < d;
                    if self.uses[w.index()] == 1
                        && !matches!(def_kind, InstKind::Iconst { .. } | InstKind::Fconst { .. })
                        // A caller-saved home (M6) does not survive a call before the set.
                        && !(self.crosses[w.index()] && caller_saved(self.home[l.index()]))
                        && before(self.tag_a[l.index()])
                        && before(self.tag_b[l.index()])
                    {
                        self.coalesce[w.index()] = Some(l.0);
                    }
                    self.tag_b[l.index()] = (gen_, q as u32);
                }
                _ => {}
            }
        }
        // Alias candidates (backward scan): `v = LocalGet(l)` may name l's home directly if
        // l is not set again before v's last use.
        for (i, inst) in insts.iter().enumerate().rev() {
            match inst.kind {
                InstKind::LocalSet(l, _) => self.tag_a[l.index()] = (gen_ | 0x8000_0000, i as u32),
                InstKind::LocalGet(l) => {
                    let v = inst.result.expect("verified");
                    let t = self.tag_a[l.index()];
                    let next_set = if t.0 == gen_ | 0x8000_0000 { t.1 } else { u32::MAX };
                    // A value that lives past a call cannot stay in a caller-saved home (M6).
                    self.alias_ok[v.index()] = next_set >= self.last_use[v.index()] && !(self.crosses[v.index()] && caller_saved(self.home[l.index()]));
                }
                _ => {}
            }
        }
        // Compare-and-branch fusion.
        if let Term::Br { cond, .. } = blk.term {
            let k = self.def_pos[cond.index()] as usize;
            if k < n
                && insts[k].result == Some(cond)
                && matches!(insts[k].kind, InstKind::Icmp { .. } | InstKind::Fcmp { .. })
                && self.uses[cond.index()] == 1
                && insts[k + 1..].iter().all(|x| matches!(x.kind, InstKind::LocalGet(_) | InstKind::LocalSet(..)))
            {
                return Some(k);
            }
        }
        None
    }

    // ------------------------------------------------------------ instructions

    fn icmp(&mut self, cc: IntCC, t: Ty, a: ValueId, b: ValueId) -> Cond {
        let bits = t.bits();
        let signed = matches!(cc, IntCC::Slt | IntCC::Sle | IntCC::Sgt | IntCC::Sge);
        let s = sz(t);
        let ra = self.use_g(a, S0);
        let ra = self.ext32(ra, bits, signed, S0);
        let folded = self.iconst_of(b).and_then(|k| {
            let v = if signed { sext_bits(k, bits) } else { (k & mask(bits)) as i64 };
            let v = if s == Sz::W && !signed { v as u32 as i64 } else { v };
            if (0..=4095).contains(&v) {
                Some((false, v as u32))
            } else if (-4095..0).contains(&v) && (signed || bits == 64) {
                Some((true, (-v) as u32))
            } else {
                None
            }
        });
        match folded {
            Some((neg, imm)) => {
                let ra = if ra == X::Zr { self.use_g_nz(a, S0) } else { ra };
                if neg {
                    self.e(enc::adds_imm(s, X::Zr, ra, imm, false));
                } else {
                    self.e(enc::subs_imm(s, X::Zr, ra, imm, false));
                }
            }
            None => {
                let rb = self.use_g(b, S1);
                let rb = self.ext32(rb, bits, signed, S1);
                self.e(enc::cmp_reg(s, ra, rb));
            }
        }
        match cc {
            IntCC::Eq => Cond::Eq,
            IntCC::Ne => Cond::Ne,
            IntCC::Slt => Cond::Lt,
            IntCC::Sle => Cond::Le,
            IntCC::Sgt => Cond::Gt,
            IntCC::Sge => Cond::Ge,
            IntCC::Ult => Cond::Lo,
            IntCC::Ule => Cond::Ls,
            IntCC::Ugt => Cond::Hi,
            IntCC::Uge => Cond::Hs,
        }
    }

    fn fcmp(&mut self, cc: FloatCC, t: Ty, a: ValueId, b: ValueId) -> Cond {
        let ra = self.use_f(a, F0);
        let rb = self.use_f(b, F1);
        self.e(enc::fcmp(fsz(t), ra, rb));
        // Unordered sets C and V: these conditions are false for NaN, except NE (true).
        match cc {
            FloatCC::Eq => Cond::Eq,
            FloatCC::Ne => Cond::Ne,
            FloatCC::Lt => Cond::Mi,
            FloatCC::Le => Cond::Ls,
            FloatCC::Gt => Cond::Gt,
            FloatCC::Ge => Cond::Ge,
        }
    }

    fn bin(&mut self, i: usize, r: ValueId, op: BinOp, t: Ty, a: ValueId, b: ValueId) {
        if op.is_float() {
            let ra = self.use_f(a, F0);
            let rb = self.use_f(b, F1);
            self.release_dying(i, &[a, b]);
            let rd = self.dst_f(i, r);
            let fop = match op {
                BinOp::FAdd => Fop2::Fadd,
                BinOp::FSub => Fop2::Fsub,
                BinOp::FMul => Fop2::Fmul,
                _ => Fop2::Fdiv,
            };
            self.e(enc::fop2(fop, fsz(t), rd, ra, rb));
            return self.fin(r);
        }
        let s = sz(t);
        let bits = t.bits();
        // Commutative: put a constant on the right.
        let (a, b) =
            if matches!(op, BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Mul) && self.iconst_of(a).is_some() && self.iconst_of(b).is_none() {
                (b, a)
            } else {
                (a, b)
            };
        let width_mask = mask(if s == Sz::W { 32 } else { 64 });
        match op {
            BinOp::Add | BinOp::Sub if self.iconst_of(b).is_some() => {
                let k = self.iconst_of(b).unwrap_or(0) & width_mask;
                let nk = k.wrapping_neg() & width_mask;
                let enc_imm = |x: u64| {
                    if x <= 4095 {
                        Some((x as u32, false))
                    } else if x & 0xfff == 0 && x >> 12 <= 4095 {
                        Some(((x >> 12) as u32, true))
                    } else {
                        None
                    }
                };
                let (pos, neg) = if op == BinOp::Add { (k, nk) } else { (nk, k) };
                if let Some((imm, sh)) = enc_imm(pos) {
                    let ra = self.use_g_nz(a, S0);
                    self.release_dying(i, &[a, b]);
                    let rd = self.dst_g(i, r);
                    self.e(enc::add_imm(s, rd, ra, imm, sh));
                    return self.fin(r);
                }
                if let Some((imm, sh)) = enc_imm(neg) {
                    let ra = self.use_g_nz(a, S0);
                    self.release_dying(i, &[a, b]);
                    let rd = self.dst_g(i, r);
                    self.e(enc::sub_imm(s, rd, ra, imm, sh));
                    return self.fin(r);
                }
            }
            BinOp::And | BinOp::Or | BinOp::Xor if self.iconst_of(b).is_some_and(|k| enc::bitmask_imm(k & width_mask, s).is_some()) => {
                let k = self.iconst_of(b).unwrap_or(0) & width_mask;
                let ra = self.use_g(a, S0);
                self.release_dying(i, &[a, b]);
                let rd = self.dst_g(i, r);
                let lop = match op {
                    BinOp::And => Logic::And,
                    BinOp::Or => Logic::Orr,
                    _ => Logic::Eor,
                };
                // Logical immediates take SP as destination field; our rd is never SP or ZR.
                self.e(enc::logic_imm(lop, s, rd, ra, k));
                return self.fin(r);
            }
            BinOp::Shl | BinOp::LShr | BinOp::AShr if self.iconst_of(b).is_some() => {
                let amt_ty = self.ty(b);
                let k = self.iconst_of(b).unwrap_or(0) & mask(amt_ty.bits());
                let ra = self.use_g(a, S0);
                self.release_dying(i, &[a, b]);
                let rd = self.dst_g(i, r);
                if k >= bits as u64 && op != BinOp::AShr {
                    self.e(enc::movw(MovW::Movz, s, rd, 0, 0));
                } else {
                    let k = k.min(bits as u64 - 1) as u32;
                    let w = if s == Sz::W { 32 } else { 64 };
                    match op {
                        BinOp::Shl => self.e(enc::lsl_imm(s, rd, ra, k)),
                        // Extract bits k..bits-1 (zero- or sign-extending): one instruction.
                        BinOp::LShr => self.e(enc::bfm(Bfm::Ubfm, s, rd, ra, k, bits.min(w) - 1)),
                        _ => self.e(enc::bfm(Bfm::Sbfm, s, rd, ra, k, bits.min(w) - 1)),
                    }
                }
                return self.fin(r);
            }
            _ => {}
        }
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor => {
                let ra = self.use_g(a, S0);
                let rb = self.use_g(b, S1);
                self.release_dying(i, &[a, b]);
                let rd = self.dst_g(i, r);
                let w = match op {
                    BinOp::Add => enc::add_reg(s, rd, ra, rb, Shift::Lsl, 0),
                    BinOp::Sub => enc::sub_reg(s, rd, ra, rb, Shift::Lsl, 0),
                    BinOp::Mul => enc::mul(s, rd, ra, rb),
                    BinOp::And => enc::logic_reg(Logic::And, s, rd, ra, rb, Shift::Lsl, 0),
                    BinOp::Or => enc::logic_reg(Logic::Orr, s, rd, ra, rb, Shift::Lsl, 0),
                    _ => enc::logic_reg(Logic::Eor, s, rd, ra, rb, Shift::Lsl, 0),
                };
                self.e(w);
            }
            BinOp::UMulHi => {
                let ra = self.use_g(a, S0);
                let rb = self.use_g(b, S1);
                if bits == 64 {
                    self.release_dying(i, &[a, b]);
                    let rd = self.dst_g(i, r);
                    self.e(enc::umulh(rd, ra, rb));
                } else {
                    // Zero-extended operands, a 64-bit product, its upper `bits` bits.
                    let za = self.zext64(ra, bits, S0);
                    let zb = self.zext64(rb, bits, S1);
                    self.release_dying(i, &[a, b]);
                    let rd = self.dst_g(i, r);
                    self.e(enc::mul(Sz::X, S2, za, zb));
                    self.e(enc::bfm(Bfm::Ubfm, Sz::X, rd, S2, bits, 63));
                }
            }
            BinOp::SDiv | BinOp::UDiv | BinOp::SRem | BinOp::URem => {
                let signed = matches!(op, BinOp::SDiv | BinOp::SRem);
                let ra = self.use_g(a, S0);
                let ra = self.ext32(ra, bits, signed, S0);
                let kb = self.iconst_of(b).map(|k| k & mask(bits));
                let rb = self.use_g(b, S1);
                let rb = self.ext32(rb, bits, signed, S1);
                match kb {
                    Some(0) => self.branch(Label::Trap, BrKind::B),
                    Some(_) => {}
                    None => self.branch(Label::Trap, BrKind::Cbz(s, rb)),
                }
                self.release_dying(i, &[a, b]);
                let rd = self.dst_g(i, r);
                let dop = if signed { Op2::Sdiv } else { Op2::Udiv };
                if matches!(op, BinOp::SDiv | BinOp::UDiv) {
                    self.e(enc::op2(dop, s, rd, ra, rb));
                } else {
                    // a - (a / b) * b; MIN % -1 == MIN - MIN*-1 == 0 with wrapping.
                    self.e(enc::op2(dop, s, S2, ra, rb));
                    self.e(enc::msub(s, rd, S2, rb, ra));
                }
            }
            BinOp::Shl | BinOp::LShr | BinOp::AShr => {
                // Amount: unsigned, of any integer type; >= width gives 0 or the sign fill.
                let at = self.ty(b);
                let ra = self.use_g(a, S0);
                let ra = match op {
                    BinOp::LShr => self.ext32(ra, bits, false, S0),
                    BinOp::AShr => self.ext32(ra, bits, true, S0),
                    _ => ra,
                };
                let rb = self.use_g(b, S1);
                let rb = if at.bits() < 32 {
                    self.ext32(rb, at.bits(), false, S1)
                } else if at.bits() == 32 && rb != X::Zr {
                    self.e(enc::mov_reg(Sz::W, S1, rb));
                    S1
                } else {
                    rb
                };
                self.release_dying(i, &[a, b]);
                let rd = self.dst_g(i, r);
                let sop = match op {
                    BinOp::Shl => Op2::Lslv,
                    BinOp::LShr => Op2::Lsrv,
                    _ => Op2::Asrv,
                };
                if op == BinOp::AShr {
                    self.mov_imm(Sz::X, S2, bits as u64 - 1);
                    self.e(enc::cmp_reg(Sz::X, rb, S2));
                    self.e(enc::csel(Csel::Csel, Sz::X, S2, rb, S2, Cond::Ls));
                    self.e(enc::op2(sop, s, rd, ra, S2));
                } else {
                    self.e(enc::op2(sop, s, S2, ra, rb));
                    let rbn = if rb == X::Zr { self.use_g_nz(b, S1) } else { rb };
                    self.e(enc::cmp_imm(Sz::X, rbn, bits));
                    self.e(enc::csel(Csel::Csel, s, rd, S2, X::Zr, Cond::Lo));
                }
            }
            _ => self.bug("unexpected binary op"),
        }
        self.fin(r);
    }

    fn cast(&mut self, i: usize, r: ValueId, op: CastOp, from: Ty, to: Ty, a: ValueId) {
        match op {
            CastOp::FPromote | CastOp::FDemote => {
                let ra = self.use_f(a, F0);
                self.release_dying(i, &[a]);
                let rd = self.dst_f(i, r);
                self.e(enc::fcvt(fsz(from), rd, ra));
            }
            CastOp::SIntToF | CastOp::UIntToF => {
                let signed = op == CastOp::SIntToF;
                let ra = self.use_g(a, S0);
                let ra = self.ext32(ra, from.bits(), signed, S0);
                self.release_dying(i, &[a]);
                let rd = self.dst_f(i, r);
                let c = if signed { Fcvt::Scvtf } else { Fcvt::Ucvtf };
                self.e(enc::int_to_float(c, fsz(to), sz(from), rd, ra));
            }
            CastOp::FToSInt | CastOp::FToUInt => {
                let ra = self.use_f(a, F0);
                self.release_dying(i, &[a]);
                let rd = self.dst_g(i, r);
                let wide = if from == Ty::F32 && to.bits() <= 32 { Sz::W } else { Sz::X };
                let c = if op == CastOp::FToSInt { Fcvt::Fcvtzs } else { Fcvt::Fcvtzu };
                self.e(enc::float_to_int(c, wide, fsz(from), rd, ra));
            }
            CastOp::PtrToInt | CastOp::IntToPtr => {
                let ra = self.use_g(a, S0);
                self.release_dying(i, &[a]);
                let rd = self.dst_g(i, r);
                self.mov_g(Ty::I64, rd, ra);
            }
            CastOp::Sext | CastOp::Zext | CastOp::Trunc => {
                let ra = self.use_g(a, S0);
                self.release_dying(i, &[a]);
                let rd = self.dst_g(i, r);
                let fb = from.bits();
                if op == CastOp::Trunc || fb >= to.bits() {
                    self.mov_g(to, rd, ra);
                } else if ra == X::Zr {
                    self.e(enc::movw(MovW::Movz, Sz::X, rd, 0, 0));
                } else if op == CastOp::Sext {
                    self.e(enc::sxt(sz(to), rd, ra, fb));
                } else if fb < 32 {
                    self.e(enc::uxt(rd, ra, fb));
                } else {
                    self.e(enc::mov_reg(Sz::W, rd, ra));
                }
            }
        }
        self.fin(r);
    }

    /// Move value `v` into argument/return register `rd` with the ABI extension `ext`.
    fn place_g(&mut self, v: ValueId, rd: X, ext: Ext) {
        let t = self.ty(v);
        let src = self.use_g(v, rd);
        let bits = t.bits();
        match ext {
            Ext::Sext if bits < 64 && src != X::Zr => {
                let to = if bits == 32 { Sz::X } else { Sz::W };
                self.e(enc::sxt(to, rd, src, bits));
            }
            Ext::Zext if bits < 32 && src != X::Zr => self.e(enc::uxt(rd, src, bits)),
            Ext::Zext if bits == 32 && src != X::Zr => self.e(enc::mov_reg(Sz::W, rd, src)),
            _ => self.mov_g(if bits <= 32 { Ty::I32 } else { Ty::I64 }, rd, src),
        }
    }
    fn place_f(&mut self, v: ValueId, rd: V) {
        let t = self.ty(v);
        let src = self.use_f(v, rd);
        self.vmove(t, rd, src);
    }

    fn call(&mut self, i: usize, sig: &Sig, args: &[ValueId], fixed: usize, target: Target, result: Option<ValueId>) {
        let mut tys = std::mem::take(&mut self.tys);
        let mut locs = std::mem::take(&mut self.locs);
        tys.clear();
        tys.extend(args.iter().map(|&a| self.ty(a)));
        assign_args_into(sig, &tys, fixed, &mut locs);
        for (k, (&a, &al)) in args.iter().zip(&locs).enumerate() {
            let t = tys[k];
            let ext = sig.params.get(k).map(|p| p.ext).unwrap_or(Ext::None);
            match al {
                // x8 is the address temporary: the indirect result address goes last.
                ArgLoc::G(8) => {}
                ArgLoc::G(n) => self.place_g(a, X::R(n), ext),
                ArgLoc::F(n) => self.place_f(a, V(n)),
                ArgLoc::Stack(off) => {
                    if t.is_simd_reg() {
                        let s = self.use_f(a, F0);
                        // `mem`: any offset (M6: areas beyond the scaled 12-bit range); AT is
                        // free here, the indirect result address goes to x8 after this loop.
                        self.mem(Ls::Str(mem_of(t)), Rt::V(s), X::Sp, off as i64);
                    } else {
                        let s = self.use_g(a, S0);
                        self.mem(Ls::Str(mem_of(t)), Rt::X(s), X::Sp, off as i64);
                    }
                }
                ArgLoc::VarStack(off) => {
                    if t.is_float() {
                        let s = self.use_f(a, F0);
                        let s = if t == Ty::F32 {
                            self.e(enc::fcvt(Fsz::S, F0, s));
                            F0
                        } else {
                            s
                        };
                        self.mem(Ls::Str(Mem::D), Rt::V(s), X::Sp, off as i64);
                    } else {
                        let s = self.use_g(a, S0);
                        let s = if t.bits() < 64 && s != X::Zr {
                            self.e(enc::sxt(Sz::X, S0, s, t.bits()));
                            S0
                        } else {
                            s
                        };
                        self.mem(Ls::Str(Mem::X), Rt::X(s), X::Sp, off as i64);
                    }
                }
            }
        }
        if sig.sret {
            self.place_g(args[0], AT, Ext::None);
        }
        self.tys = tys;
        self.locs = locs;
        // An indirect callee is read last: it never lives in an argument register (only
        // call arguments are hinted there) or in x8.
        let callee = match target {
            Target::Reg(v) => Some((v, self.use_g(v, S0))),
            Target::Sym(_) => None,
        };
        self.release_dying(i, args);
        match (target, callee) {
            (Target::Sym(sym), _) => {
                self.reloc(RelocKind::Branch26, sym);
                self.e(enc::bl(0));
            }
            (Target::Reg(_), Some((v, rc))) => {
                self.release_dying(i, &[v]);
                self.e(enc::blr(rc));
            }
            _ => unreachable!(),
        }
        // Further results: registers by class, after the first result's.
        self.call_rets.clear();
        let (mut ng, mut nf) = (0u8, 0u8);
        for p in sig.results() {
            let n = if p.ty.is_simd_reg() { &mut nf } else { &mut ng };
            self.call_rets.push((p.ty, *n));
            *n += 1;
        }
        if let Some(r) = result {
            if self.ty(r).is_simd_reg() {
                let rd = self.dst_f(i, r);
                self.vmove(self.ty(r), rd, V(0));
            } else {
                let rd = self.dst_g(i, r);
                self.mov_g(Ty::I64, rd, X::R(0));
            }
            self.fin(r);
        }
    }

    fn local_set(&mut self, l: u32, v: ValueId) {
        let h = self.home[l as usize];
        if self.loc[v.index()] == h && h != Loc::Unset {
            return; // computed in place (coalesced) or a self-assignment of an alias
        }
        let t = self.f.locals[l as usize];
        match h {
            Loc::G(r) => {
                let src = self.use_g(v, X::R(r));
                self.mov_g(Ty::I64, X::R(r), src);
            }
            Loc::F(r) => {
                let src = self.use_f(v, V(r));
                self.vmove(if t == Ty::V128 { t } else { Ty::F64 }, V(r), src);
            }
            Loc::Slot(off) => {
                if t.is_simd_reg() {
                    let s = self.use_f(v, F0);
                    self.slot_t(false, Rt::V(s), off, t);
                } else {
                    let s = self.use_g(v, S0);
                    self.slot(false, Rt::X(s), off);
                }
            }
            _ => self.bug("local without a home"),
        }
    }

    fn local_get(&mut self, i: usize, l: u32, r: ValueId) {
        let h = self.home[l as usize];
        if self.mode == Mode::Fast && self.coalesce[r.index()].is_none() && self.alias_ok[r.index()] {
            self.loc[r.index()] = h;
            self.owned[r.index()] = false;
            let until = self.last_use[r.index()];
            let cur = self.alias_until[l as usize];
            let prev = if cur.0 == self.gen_ { cur.1 } else { 0 };
            self.alias_until[l as usize] = (self.gen_, prev.max(until));
            return;
        }
        let t = self.f.locals[l as usize];
        if t.is_simd_reg() {
            let rd = self.dst_f(i, r);
            match h {
                Loc::F(hr) => self.vmove(if t == Ty::V128 { t } else { Ty::F64 }, rd, V(hr)),
                Loc::Slot(off) => self.slot_t(true, Rt::V(rd), off, t),
                _ => self.bug("local without a home"),
            }
        } else {
            let rd = self.dst_g(i, r);
            match h {
                Loc::G(hr) => self.mov_g(Ty::I64, rd, X::R(hr)),
                Loc::Slot(off) => self.slot(true, Rt::X(rd), off),
                _ => self.bug("local without a home"),
            }
        }
        self.fin(r);
    }

    fn inst(&mut self, i: usize, kind: &InstKind, result: Option<ValueId>) {
        // Pure instructions whose value is never used are skipped (division traps, so it is
        // not pure; calls and stores always run).
        if let Some(r) = result {
            let pure = matches!(
                kind,
                InstKind::Iconst { .. }
                    | InstKind::Fconst { .. }
                    | InstKind::LocalGet(_)
                    | InstKind::GlobalGet(_)
                    | InstKind::DataAddr(_)
                    | InstKind::SlotAddr(_)
                    | InstKind::StaticAddr(_)
                    | InstKind::FuncAddr(_)
                    | InstKind::ExternAddr(_)
                    | InstKind::PtrAdd { .. }
                    | InstKind::CallResult { .. }
                    | InstKind::Un { .. }
                    | InstKind::Icmp { .. }
                    | InstKind::Fcmp { .. }
                    | InstKind::Cast { .. }
                    | InstKind::VBin { .. }
                    | InstKind::VUn { .. }
                    | InstKind::VCmp { .. }
                    | InstKind::VSplat { .. }
                    | InstKind::VInsert { .. }
                    | InstKind::VSelect { .. }
            ) || matches!(kind, InstKind::Bin { op, .. } if !matches!(op, BinOp::SDiv | BinOp::UDiv | BinOp::SRem | BinOp::URem));
            if pure && self.uses[r.index()] == 0 {
                let mut ops = std::mem::take(&mut self.ops);
                ops.clear();
                operands(self.f, kind, |v| ops.push(v));
                self.release_dying(i, &ops);
                self.ops = ops;
                return;
            }
        }
        let r = result.unwrap_or(ValueId(u32::MAX));
        match kind {
            InstKind::Iconst { imm, .. } => {
                self.loc[r.index()] = Loc::IConst(*imm);
                if self.mode == Mode::Baseline || self.coalesce[r.index()].is_some() {
                    let t = self.ty(r);
                    let rd = self.dst_g(i, r);
                    self.mov_imm(sz(t), rd, *imm);
                    self.fin(r);
                }
            }
            InstKind::Fconst { value, .. } => {
                self.loc[r.index()] = Loc::FConst(value.to_bits());
                if self.mode == Mode::Baseline {
                    let t = self.ty(r);
                    let rd = self.dst_f(i, r);
                    self.mov_fimm(fsz(t), rd, *value);
                    self.fin(r);
                }
            }
            InstKind::LocalGet(l) => self.local_get(i, l.0, r),
            InstKind::LocalSet(l, v) => {
                self.local_set(l.0, *v);
                self.release_dying(i, &[*v]);
            }
            InstKind::GlobalGet(g) => {
                let t = self.m.globals[g.index()].ty;
                // The destination first: choosing it may emit an eviction store, which must
                // not land between the relocations and the instructions they patch.
                let rt = if t.is_float() { Rt::V(self.dst_f(i, r)) } else { Rt::X(self.dst_g(i, r)) };
                self.reloc(RelocKind::Page21, Sym::Global(g.0));
                self.e(enc::adrp(AT, 0));
                self.reloc(RelocKind::PageOff12, Sym::Global(g.0));
                self.e(enc::ls_uimm(Ls::Ldr(mem_of(t)), rt, AT, 0));
                self.fin(r);
            }
            InstKind::GlobalSet(g, v) => {
                let t = self.m.globals[g.index()].ty;
                let rt = if t.is_float() { Rt::V(self.use_f(*v, F0)) } else { Rt::X(self.use_g(*v, S0)) };
                self.reloc(RelocKind::Page21, Sym::Global(g.0));
                self.e(enc::adrp(AT, 0));
                self.reloc(RelocKind::PageOff12, Sym::Global(g.0));
                self.e(enc::ls_uimm(Ls::Str(mem_of(t)), rt, AT, 0));
                self.release_dying(i, &[*v]);
            }
            InstKind::DataAddr(d) => {
                let rd = self.dst_g(i, r);
                self.reloc(RelocKind::Page21, Sym::Data(d.0));
                self.e(enc::adrp(rd, 0));
                self.reloc(RelocKind::PageOff12, Sym::Data(d.0));
                self.e(enc::add_imm(Sz::X, rd, rd, 0, false));
                self.fin(r);
            }
            InstKind::Bin { op, ty, a, b } => self.bin(i, r, *op, *ty, *a, *b),
            InstKind::Un { op, ty, a } => {
                if matches!(op, UnOp::FNeg | UnOp::FSqrt | UnOp::FCeil | UnOp::FFloor | UnOp::FTrunc | UnOp::FNearest) {
                    let ra = self.use_f(*a, F0);
                    self.release_dying(i, &[*a]);
                    let rd = self.dst_f(i, r);
                    self.e(match op {
                        UnOp::FNeg => enc::fneg(fsz(*ty), rd, ra),
                        UnOp::FSqrt => enc::fsqrt(fsz(*ty), rd, ra),
                        UnOp::FNearest => enc::frint(0, fsz(*ty), rd, ra),
                        UnOp::FCeil => enc::frint(1, fsz(*ty), rd, ra),
                        UnOp::FFloor => enc::frint(2, fsz(*ty), rd, ra),
                        _ => enc::frint(3, fsz(*ty), rd, ra),
                    });
                } else if matches!(op, UnOp::Clz | UnOp::Ctz | UnOp::Bswap) {
                    // Narrow values may carry garbage above their width; intermediate
                    // results go through S1 (the destination is written last).
                    let ra = self.use_g(*a, S0);
                    self.release_dying(i, &[*a]);
                    let rd = self.dst_g(i, r);
                    let bits = ty.bits();
                    match (op, bits) {
                        (UnOp::Clz, 8 | 16) => {
                            self.e(enc::uxt(S1, ra, bits));
                            self.e(enc::clz(Sz::W, S1, S1));
                            self.e(enc::sub_imm(Sz::W, rd, S1, 32 - bits, false));
                        }
                        (UnOp::Clz, _) => self.e(enc::clz(sz(*ty), rd, ra)),
                        (UnOp::Ctz, 8 | 16) => {
                            self.e(enc::logic_imm(Logic::Orr, Sz::W, S1, ra, 1u64 << bits));
                            self.e(enc::rbit(Sz::W, S1, S1));
                            self.e(enc::clz(Sz::W, rd, S1));
                        }
                        (UnOp::Ctz, _) => {
                            self.e(enc::rbit(sz(*ty), S1, ra));
                            self.e(enc::clz(sz(*ty), rd, S1));
                        }
                        (UnOp::Bswap, 8) => self.e(enc::uxt(rd, ra, 8)),
                        (UnOp::Bswap, 16) => {
                            self.e(enc::rev16(Sz::W, S1, ra));
                            self.e(enc::uxt(rd, S1, 16));
                        }
                        _ => self.e(enc::rev(sz(*ty), rd, ra)),
                    }
                } else {
                    let ra = self.use_g(*a, S0);
                    self.release_dying(i, &[*a]);
                    let rd = self.dst_g(i, r);
                    let s = sz(*ty);
                    if *op == UnOp::Neg {
                        self.e(enc::neg(s, rd, ra));
                    } else {
                        self.e(enc::logic_reg(Logic::Orn, s, rd, X::Zr, ra, Shift::Lsl, 0));
                    }
                }
                self.fin(r);
            }
            InstKind::Icmp { cc, ty, a, b } => {
                let c = self.icmp(*cc, *ty, *a, *b);
                self.release_dying(i, &[*a, *b]);
                let rd = self.dst_g(i, r);
                self.e(enc::cset(Sz::W, rd, c));
                self.fin(r);
            }
            InstKind::Fcmp { cc, ty, a, b } => {
                let c = self.fcmp(*cc, *ty, *a, *b);
                self.release_dying(i, &[*a, *b]);
                let rd = self.dst_g(i, r);
                self.e(enc::cset(Sz::W, rd, c));
                self.fin(r);
            }
            InstKind::Cast { op, from, to, a } => self.cast(i, r, *op, *from, *to, *a),
            InstKind::Call { func, args } => {
                let sig = &self.m.funcs[func.index()].sig;
                let fun = self.f;
                let args = fun.args(*args);
                self.call(i, sig, args, args.len(), Target::Sym(Sym::Func(func.0)), result);
            }
            InstKind::CallExtern { ext, args, fixed } => {
                let x = &self.m.externs[ext.index()];
                let fun = self.f;
                let args = fun.args(*args);
                let fixed = if x.variadic { *fixed as usize } else { args.len() };
                self.call(i, &x.sig, args, fixed, Target::Sym(Sym::Extern(ext.0)), result);
            }
            InstKind::CallIndirect { callee, sig, args } => {
                let sig = &self.m.sigs[sig.index()];
                let fun = self.f;
                let args = fun.args(*args);
                self.call(i, sig, args, args.len(), Target::Reg(*callee), result);
            }
            InstKind::FuncAddr(fi) => {
                let rd = self.dst_g(i, r);
                self.reloc(RelocKind::Page21, Sym::Func(fi.0));
                self.e(enc::adrp(rd, 0));
                self.reloc(RelocKind::PageOff12, Sym::Func(fi.0));
                self.e(enc::add_imm(Sz::X, rd, rd, 0, false));
                self.fin(r);
            }
            InstKind::ExternAddr(x) => {
                let rd = self.dst_g(i, r);
                self.reloc(RelocKind::GotPage21, Sym::Extern(x.0));
                self.e(enc::adrp(rd, 0));
                self.reloc(RelocKind::GotPageOff12, Sym::Extern(x.0));
                self.e(enc::ls_uimm(Ls::Ldr(Mem::X), Rt::X(rd), rd, 0));
                self.fin(r);
            }
            InstKind::CallResult { idx } => {
                let (t, n) = self.call_rets[*idx as usize];
                if t.is_simd_reg() {
                    let rd = self.dst_f(i, r);
                    self.vmove(t, rd, V(n));
                } else {
                    let rd = self.dst_g(i, r);
                    self.mov_g(Ty::I64, rd, X::R(n));
                }
                self.fin(r);
            }
            InstKind::SlotAddr(sl) => {
                let off = self.slot_off[sl.index()];
                self.addr_value(i, r, off);
            }
            InstKind::StaticAddr(st) if self.m.statics[st.index()].thread_local => {
                // The current thread's instance (Mach-O TLV): load the descriptor's address,
                // then call its thunk (`tlv_get_addr`: x0 in and out; it may clobber x16, x17
                // and lr, and the allocator treats the sequence as a call).
                let rd = self.dst_g(i, r);
                let x0 = X::R(0);
                self.reloc(RelocKind::TlvPage21, Sym::Static(st.0));
                self.e(enc::adrp(x0, 0));
                self.reloc(RelocKind::TlvPageOff12, Sym::Static(st.0));
                self.e(enc::ls_uimm(Ls::Ldr(Mem::X), Rt::X(x0), x0, 0));
                self.e(enc::ls_uimm(Ls::Ldr(Mem::X), Rt::X(S0), x0, 0));
                self.e(enc::blr(S0));
                if rd != x0 {
                    self.e(enc::mov_reg(Sz::X, rd, x0));
                }
                self.fin(r);
            }
            InstKind::StaticAddr(st) => {
                let rd = self.dst_g(i, r);
                self.reloc(RelocKind::Page21, Sym::Static(st.0));
                self.e(enc::adrp(rd, 0));
                self.reloc(RelocKind::PageOff12, Sym::Static(st.0));
                self.e(enc::add_imm(Sz::X, rd, rd, 0, false));
                self.fin(r);
            }
            InstKind::PtrAdd { ptr, idx, scale, off } => self.ptr_add(i, r, *ptr, *idx, *scale, *off as i64),
            InstKind::Load { ty, ptr, off } => {
                let (base, o) = self.addr_of(*ptr, *off as i64, ty.bytes() as i64, S0);
                self.release_dying(i, &[*ptr]);
                let rt = if ty.is_simd_reg() { Rt::V(self.dst_f(i, r)) } else { Rt::X(self.dst_g(i, r)) };
                self.mem(Ls::Ldr(mem_of(*ty)), rt, base, o);
                self.fin(r);
            }
            InstKind::Store { ty, ptr, off, val } => {
                // The value first: materializing a float constant goes through S0, which may
                // then hold the base address.
                let rt = if ty.is_simd_reg() { Rt::V(self.use_f(*val, F0)) } else { Rt::X(self.use_g(*val, S1)) };
                let (base, o) = self.addr_of(*ptr, *off as i64, ty.bytes() as i64, S0);
                self.mem(Ls::Str(mem_of(*ty)), rt, base, o);
                self.release_dying(i, &[*ptr, *val]);
            }
            InstKind::MemCopy { dst, src, size } => {
                self.mem_move(*dst, *src, *size);
                self.release_dying(i, &[*dst, *src]);
            }
            InstKind::MemZero { dst, size } => {
                self.mem_copy(*dst, None, *size);
                self.release_dying(i, &[*dst]);
            }
            InstKind::BoundsCheck { idx, len } => {
                // Trap unless idx < len (unsigned).
                self.cmp_u64(*idx, *len);
                self.branch(Label::Trap, BrKind::Cond(Cond::Hs));
                self.release_dying(i, &[*idx, *len]);
            }
            InstKind::SliceCheck { lo, hi, len } => {
                // Trap unless lo <= hi <= len (unsigned).
                self.cmp_u64(*lo, *hi);
                self.branch(Label::Trap, BrKind::Cond(Cond::Hi));
                self.cmp_u64(*hi, *len);
                self.branch(Label::Trap, BrKind::Cond(Cond::Hi));
                self.release_dying(i, &[*lo, *hi, *len]);
            }
            InstKind::AtomicLoad { ty, ptr, order } => self.atomic_load(i, r, *ty, *ptr, *order),
            InstKind::AtomicStore { ty, ptr, val, order } => self.atomic_store(i, *ty, *ptr, *val, *order),
            InstKind::AtomicRmw { op, ty, ptr, val, order } => self.atomic_rmw(i, r, *op, *ty, *ptr, *val, *order),
            InstKind::AtomicCas { ty, ptr, expected, new, success, failure } => self.atomic_cas(i, r, *ty, *ptr, *expected, *new, *success, *failure),
            // `intrinsics.cpu_relax`: `isb`, as upstream emits on arm64.
            InstKind::SpinHint => self.e(Ok(enc::ISB)),
            InstKind::ReadCycleCounter { frequency } => {
                let rd = self.dst_g(i, r);
                self.e(enc::mrs_counter(*frequency, rd));
                self.fin(r);
            }
            InstKind::Alloca { size, align } => self.alloca(i, r, *size, *align),
            InstKind::VBin { op, lanes, a, b } => self.vbin(i, r, *op, *lanes, *a, *b),
            InstKind::VUn { op, lanes, a } => {
                let x = self.use_f(*a, F0);
                self.release_dying(i, &[*a]);
                let d = self.dst_f(i, r);
                let t = vsz(*lanes);
                self.e(match op {
                    VecUn::Neg if lanes.is_float() => enc::vfneg(t, d, x),
                    VecUn::Neg => enc::vneg(t, d, x),
                    VecUn::Not => enc::vnot(d, x),
                });
                self.fin(r);
            }
            InstKind::VCmp { cc, lanes, a, b } => self.vcmp(i, r, *cc, *lanes, *a, *b),
            InstKind::VSplat { lanes, a } => {
                let t = vsz(*lanes);
                if lanes.is_float() {
                    let x = self.use_f(*a, F0);
                    self.release_dying(i, &[*a]);
                    let d = self.dst_f(i, r);
                    self.e(enc::dup_elem0(t, d, x));
                } else {
                    let x = self.use_g(*a, S0);
                    self.release_dying(i, &[*a]);
                    let d = self.dst_f(i, r);
                    self.e(enc::dup_gp(t, d, x));
                }
                self.fin(r);
            }
            InstKind::VInsert { lanes, v, lane, a } => {
                // Into a scratch register first: the destination may be `a`'s register.
                let t = vsz(*lanes);
                let x = self.use_f(*v, F0);
                self.vmove(Ty::V128, F2, x);
                if lanes.is_float() {
                    let s = self.use_f(*a, F1);
                    self.e(enc::ins_elem0(t, F2, *lane, s));
                } else {
                    let s = self.use_g(*a, S0);
                    self.e(enc::ins_gp(t, F2, *lane, s));
                }
                self.release_dying(i, &[*v, *a]);
                let d = self.dst_f(i, r);
                self.vmove(Ty::V128, d, F2);
                self.fin(r);
            }
            InstKind::VSelect { mask, a, b } => {
                let x = self.use_f(*a, F0);
                let y = self.use_f(*b, F1);
                let m = self.use_f(*mask, F2);
                self.vmove(Ty::V128, F2, m);
                self.release_dying(i, &[*mask, *a, *b]);
                let d = self.dst_f(i, r);
                self.e(enc::v3(V3::Bsl, Vsz::B, F2, x, y));
                self.vmove(Ty::V128, d, F2);
                self.fin(r);
            }
            InstKind::Fence { order, thread } => {
                // A signal fence (`thread` false) only keeps the compiler from moving
                // accesses across it, which this backend never does: it emits nothing.
                if *thread {
                    // LLVM's AArch64 selection: `dmb ishld` for an acquire fence, else `dmb ish`.
                    self.e(enc::dmb_ish(*order == AtomicOrder::Acquire || *order == AtomicOrder::Consume));
                }
            }
        }
    }

    /// `alloca` (M7): move sp down by the size rounded up to 16 (plus `align - 16` when the
    /// alignment exceeds sp's), keeping the outgoing-argument area at the new sp; the memory
    /// starts just above that area. Slots are addressed from x28 (`fb`), which does not move.
    /// Like official Odin's LLVM output (`LLVMBuildArrayAlloca`), no stack probe is emitted.
    /// A lane-wise vector operation (M7.5). Operands in F0/F1 when not in registers; the
    /// `Min`/`Max` of floats is `a < b ? a : b` (`fcmgt` then `bsl`, ordered like Odin's
    /// `simd_min`), computed in F2 and moved to the destination last.
    fn vbin(&mut self, i: usize, r: ValueId, op: VecOp, l: Lanes, a: ValueId, b: ValueId) {
        let x = self.use_f(a, F0);
        let y = self.use_f(b, F1);
        self.release_dying(i, &[a, b]);
        let d = self.dst_f(i, r);
        let t = vsz(l);
        let fl = l.is_float();
        let simple = match op {
            VecOp::Add => Some(if fl { V3::Fadd } else { V3::Add }),
            VecOp::Sub => Some(if fl { V3::Fsub } else { V3::Sub }),
            VecOp::Mul => Some(if fl { V3::Fmul } else { V3::Mul }),
            VecOp::Div => Some(V3::Fdiv),
            VecOp::And => Some(V3::And),
            VecOp::Or => Some(V3::Orr),
            VecOp::Xor => Some(V3::Eor),
            VecOp::AndNot => Some(V3::Bic),
            VecOp::SMin => Some(V3::Smin),
            VecOp::SMax => Some(V3::Smax),
            VecOp::UMin => Some(V3::Umin),
            VecOp::UMax => Some(V3::Umax),
            VecOp::SAddSat => Some(V3::Sqadd),
            VecOp::UAddSat => Some(V3::Uqadd),
            VecOp::SSubSat => Some(V3::Sqsub),
            VecOp::USubSat => Some(V3::Uqsub),
            VecOp::Ushl => Some(V3::Ushl),
            VecOp::Sshl => Some(V3::Sshl),
            VecOp::FMin | VecOp::FMax => None,
        };
        match simple {
            Some(o) => self.e(enc::v3(o, t, d, x, y)),
            None => {
                // FMin: mask = b > a (a < b); FMax: mask = a > b.
                let (p, q) = if op == VecOp::FMin { (y, x) } else { (x, y) };
                self.e(enc::v3(V3::Fcmgt, t, F2, p, q));
                self.e(enc::v3(V3::Bsl, Vsz::B, F2, x, y));
                self.vmove(Ty::V128, d, F2);
            }
        }
        self.fin(r);
    }

    /// A lane-wise comparison (M7.5): all-ones lanes where `cc` holds. `<`/`<=` swap the
    /// operands of `>`/`>=`; `!=` complements `==` (unordered for floats).
    fn vcmp(&mut self, i: usize, r: ValueId, cc: VecCC, l: Lanes, a: ValueId, b: ValueId) {
        let x = self.use_f(a, F0);
        let y = self.use_f(b, F1);
        self.release_dying(i, &[a, b]);
        let d = self.dst_f(i, r);
        let t = vsz(l);
        let (op, swap, not) = match cc {
            VecCC::Int(c) => match c {
                IntCC::Eq => (V3::Cmeq, false, false),
                IntCC::Ne => (V3::Cmeq, false, true),
                IntCC::Sgt => (V3::Cmgt, false, false),
                IntCC::Sge => (V3::Cmge, false, false),
                IntCC::Slt => (V3::Cmgt, true, false),
                IntCC::Sle => (V3::Cmge, true, false),
                IntCC::Ugt => (V3::Cmhi, false, false),
                IntCC::Uge => (V3::Cmhs, false, false),
                IntCC::Ult => (V3::Cmhi, true, false),
                IntCC::Ule => (V3::Cmhs, true, false),
            },
            VecCC::Float(c) => match c {
                FloatCC::Eq => (V3::Fcmeq, false, false),
                FloatCC::Ne => (V3::Fcmeq, false, true),
                FloatCC::Gt => (V3::Fcmgt, false, false),
                FloatCC::Ge => (V3::Fcmge, false, false),
                FloatCC::Lt => (V3::Fcmgt, true, false),
                FloatCC::Le => (V3::Fcmge, true, false),
            },
        };
        let (p, q) = if swap { (y, x) } else { (x, y) };
        if not {
            self.e(enc::v3(op, t, F2, p, q));
            self.e(enc::vnot(d, F2));
        } else {
            self.e(enc::v3(op, t, d, p, q));
        }
        self.fin(r);
    }

    fn alloca(&mut self, i: usize, r: ValueId, size: ValueId, align: u32) {
        assert!(self.fb != X::Sp, "alloca without a frame base");
        let extra = align.saturating_sub(16) as u64;
        // Not the zero register: in `add` (immediate) register 31 is sp (M7 audit: a constant
        // size 0 failed to encode).
        let n = self.use_g_nz(size, S0);
        self.add_off(S1, n, (15 + extra) as i64);
        self.release_dying(i, &[size]);
        self.e(enc::logic_imm(Logic::And, Sz::X, S1, S1, !15u64));
        self.e(enc::mov_sp(S0, X::Sp));
        self.e(enc::sub_reg(Sz::X, S0, S0, S1, Shift::Lsl, 0));
        self.e(enc::mov_sp(X::Sp, S0));
        let rd = self.dst_g(i, r);
        self.add_off(rd, X::Sp, self.outgoing as i64);
        if extra != 0 {
            self.add_off(rd, rd, align as i64 - 1);
            self.e(enc::logic_imm(Logic::And, Sz::X, rd, rd, !(align as u64 - 1)));
        }
        self.fin(r);
    }

    /// The result `r` of instruction `i` is the address sp + `off`: kept as a rematerialized
    /// location in Fast mode (unless it is computed into a local's home), else computed.
    fn addr_value(&mut self, i: usize, r: ValueId, off: u32) {
        if self.mode == Mode::Fast && self.coalesce[r.index()].is_none() {
            self.loc[r.index()] = Loc::Addr(off);
            self.owned[r.index()] = false;
            return;
        }
        let rd = self.dst_g(i, r);
        self.add_off(rd, self.fb, off as i64);
        self.fin(r);
    }

    fn ptr_add(&mut self, i: usize, r: ValueId, ptr: ValueId, idx: Option<ValueId>, scale: u32, off: i64) {
        // A constant (or zero-scaled) index folds into the offset.
        let (var, off) = match idx {
            Some(_) if scale == 0 => (None, off),
            Some(v) => match self.iconst_of(v) {
                Some(k) => (None, off.wrapping_add((k as i64).wrapping_mul(scale as i64))),
                None => (Some(v), off),
            },
            None => (None, off),
        };
        if var.is_none()
            && let Loc::Addr(a) = self.loc[ptr.index()]
        {
            let o = a as i64 + off;
            if (0..(1 << 24)).contains(&o) {
                self.release_dying(i, &[ptr]);
                if let Some(v) = idx {
                    self.release_dying(i, &[v]);
                }
                return self.addr_value(i, r, o as u32);
            }
        }
        let base = self.use_g_nz(ptr, S0);
        let ri = var.map(|v| self.use_g(v, S1));
        self.release_dying(i, &[ptr]);
        if let Some(v) = idx {
            self.release_dying(i, &[v]);
        }
        let rd = self.dst_g(i, r);
        // Intermediates go to S0/AT; only the last instruction writes rd (which may share a
        // register with an operand).
        match ri {
            Some(ri) => {
                let tmp = if off == 0 { rd } else { S0 };
                if scale.is_power_of_two() {
                    self.e(enc::add_reg(Sz::X, tmp, base, ri, Shift::Lsl, scale.trailing_zeros()));
                } else {
                    self.mov_imm(Sz::X, AT, scale as u64);
                    self.e(enc::madd(Sz::X, tmp, ri, AT, base));
                }
                if off != 0 {
                    self.add_off(rd, S0, off);
                }
            }
            None => self.add_off(rd, base, off),
        }
        self.fin(r);
    }

    /// `cmp a, b` as unsigned 64-bit values.
    fn cmp_u64(&mut self, a: ValueId, b: ValueId) {
        if let Some(k) = self.iconst_of(b)
            && k < 4096
        {
            let ra = self.use_g_nz(a, S0);
            self.e(enc::cmp_imm(Sz::X, ra, k as u32));
        } else {
            let ra = self.use_g(a, S0);
            let rb = self.use_g(b, S1);
            self.e(enc::cmp_reg(Sz::X, ra, rb));
        }
    }

    /// `MemCopy`, with `memmove` semantics (M5.5, audit A-02: `p^ = q^` through two pointers
    /// into one object may overlap partially). Registers: S0 = source, S1 = destination,
    /// S2 = loop counter, AT/S2 and F0/F1 = data.
    /// - Up to 32 bytes, every byte is loaded before any is stored: at most four overlapping
    ///   8-byte windows (smaller sizes: one or two windows of 1, 2 or 4 bytes).
    /// - Larger copies test the direction at run time. Forward (`dst <= src`, unsigned) copies
    ///   16-byte chunks then the tail pieces in ascending order; backward (`dst > src`) the tail
    ///   pieces then the chunks in descending order. Each chunk or piece is loaded before it is
    ///   stored, so a store never overwrites source bytes that are still to be read: forward,
    ///   every source byte below the stored range has been read; backward, every one above it.
    fn mem_move(&mut self, dst: ValueId, src: ValueId, size: u32) {
        if size == 0 {
            return;
        }
        let n = size as i64;
        if size <= 32 {
            let s_base = self.use_g_nz(src, S0);
            let d_base = self.use_g_nz(dst, S1);
            let (a, b) = (Rt::X(AT), Rt::X(S2));
            let w: &[(Mem, i64, Rt)] = match size {
                1 => &[(Mem::B, 0, a)],
                2 => &[(Mem::H, 0, a)],
                3 => &[(Mem::H, 0, a), (Mem::B, 2, b)],
                4 => &[(Mem::W, 0, a)],
                5..=7 => &[(Mem::W, 0, a), (Mem::W, n - 4, b)],
                8 => &[(Mem::X, 0, a)],
                9..=16 => &[(Mem::X, 0, a), (Mem::X, n - 8, b)],
                _ => &[(Mem::X, 0, a), (Mem::X, 8, b), (Mem::D, n - 16, Rt::V(F0)), (Mem::D, n - 8, Rt::V(F1))],
            };
            for &(m, o, r) in w {
                self.mem(Ls::Ldr(m), r, s_base, o);
            }
            for &(m, o, r) in w {
                self.mem(Ls::Str(m), r, d_base, o);
            }
            return;
        }
        let k = size / 16;
        let mut tail = Vec::new();
        let mut o = 0i64;
        let r = (size % 16) as i64;
        while o < r {
            let m = match r - o {
                8.. => Mem::X,
                4..=7 => Mem::W,
                2..=3 => Mem::H,
                _ => Mem::B,
            };
            tail.push((m, o));
            o += m.bytes();
        }
        if size <= INLINE_MEM {
            let s_base = self.use_g_nz(src, S0);
            let d_base = self.use_g_nz(dst, S1);
            let start = (k * 16) as i64;
            let chunk = |me: &mut Self, i: u32| {
                let o = (i * 16) as i64;
                me.e(enc::pair(true, Idx::Offset, Rt::X(AT), Rt::X(S2), s_base, o));
                me.e(enc::pair(false, Idx::Offset, Rt::X(AT), Rt::X(S2), d_base, o));
            };
            let piece = |me: &mut Self, m: Mem, o: i64| {
                me.mem(Ls::Ldr(m), Rt::X(AT), s_base, start + o);
                me.mem(Ls::Str(m), Rt::X(AT), d_base, start + o);
            };
            self.e(enc::cmp_reg(Sz::X, d_base, s_base));
            let to_back = self.placeholder();
            for i in 0..k {
                chunk(self, i);
            }
            for &(m, o) in &tail {
                piece(self, m, o);
            }
            let to_end = self.placeholder();
            let back = self.code.len();
            for &(m, o) in tail.iter().rev() {
                piece(self, m, o);
            }
            for i in (0..k).rev() {
                chunk(self, i);
            }
            let end = self.code.len();
            self.patch(to_back, enc::b_cond(Cond::Hi, (back - to_back) as i64 * 4));
            self.patch(to_end, enc::b((end - to_end) as i64 * 4));
            return;
        }
        let s_base = self.own_g(src, S0);
        let d_base = self.own_g(dst, S1);
        self.e(enc::cmp_reg(Sz::X, d_base, s_base));
        let to_back = self.placeholder();
        // Forward: chunks with post-increment, then the tail at the advanced bases.
        self.mov_imm(Sz::X, S2, k as u64);
        let top = self.code.len();
        self.e(enc::pair(true, Idx::Post, Rt::V(F0), Rt::V(F1), s_base, 16));
        self.e(enc::pair(false, Idx::Post, Rt::V(F0), Rt::V(F1), d_base, 16));
        self.e(enc::subs_imm(Sz::X, S2, S2, 1, false));
        let up = (top as i64 - self.code.len() as i64) * 4;
        self.e(enc::b_cond(Cond::Ne, up));
        for &(m, o) in &tail {
            self.mem(Ls::Ldr(m), Rt::X(AT), s_base, o);
            self.mem(Ls::Str(m), Rt::X(AT), d_base, o);
        }
        let to_end = self.placeholder();
        // Backward: the bases move to the tail, the tail is copied highest piece first, then
        // the chunks with pre-decrement.
        let back = self.code.len();
        self.add_off(s_base, s_base, n - r);
        self.add_off(d_base, d_base, n - r);
        for &(m, o) in tail.iter().rev() {
            self.mem(Ls::Ldr(m), Rt::X(AT), s_base, o);
            self.mem(Ls::Str(m), Rt::X(AT), d_base, o);
        }
        self.mov_imm(Sz::X, S2, k as u64);
        let top = self.code.len();
        self.e(enc::pair(true, Idx::Pre, Rt::V(F0), Rt::V(F1), s_base, -16));
        self.e(enc::pair(false, Idx::Pre, Rt::V(F0), Rt::V(F1), d_base, -16));
        self.e(enc::subs_imm(Sz::X, S2, S2, 1, false));
        let up = (top as i64 - self.code.len() as i64) * 4;
        self.e(enc::b_cond(Cond::Ne, up));
        let end = self.code.len();
        self.patch(to_back, enc::b_cond(Cond::Hi, (back - to_back) as i64 * 4));
        self.patch(to_end, enc::b((end - to_end) as i64 * 4));
    }

    /// Reserve one instruction for a branch patched by [`Self::patch`].
    fn placeholder(&mut self) -> usize {
        self.code.push(enc::NOP);
        self.code.len() - 1
    }

    fn patch(&mut self, at: usize, r: Result<u32, enc::EncError>) {
        match r {
            Ok(w) => self.code[at] = w,
            Err(e) => {
                if self.err.is_none() {
                    self.err = Some(format!("{}: internal error: {e}", self.f.name));
                }
            }
        }
    }

    /// `MemCopy` (src given) or `MemZero`: inline chunks up to `INLINE_MEM` bytes, else a
    /// 16-byte `ldp`/`stp` loop through v30/v31 followed by the tail. Registers: S0 = source,
    /// S1 = destination, S2 = loop counter, AT/S2 = data.
    fn mem_copy(&mut self, dst: ValueId, src: Option<ValueId>, size: u32) {
        if size == 0 {
            return;
        }
        let (s_base, d_base);
        if size <= INLINE_MEM {
            s_base = match src {
                Some(v) => self.use_g_nz(v, S0),
                None => X::Zr,
            };
            d_base = self.use_g_nz(dst, S1);
        } else {
            s_base = match src {
                Some(v) => self.own_g(v, S0),
                None => X::Zr,
            };
            d_base = self.own_g(dst, S1);
            let n = size / 16;
            self.mov_imm(Sz::X, S2, n as u64);
            let top = self.code.len();
            match src {
                Some(_) => {
                    self.e(enc::pair(true, Idx::Post, Rt::V(F0), Rt::V(F1), s_base, 16));
                    self.e(enc::pair(false, Idx::Post, Rt::V(F0), Rt::V(F1), d_base, 16));
                }
                None => self.e(enc::pair(false, Idx::Post, Rt::X(X::Zr), Rt::X(X::Zr), d_base, 16)),
            }
            self.e(enc::subs_imm(Sz::X, S2, S2, 1, false));
            let back = (top as i64 - self.code.len() as i64) * 4;
            self.e(enc::b_cond(Cond::Ne, back));
        }
        let start = if size <= INLINE_MEM { 0 } else { size / 16 * 16 };
        let mut k = 0u32;
        let rest = size - start;
        while k < rest {
            let left = rest - k;
            let o = k as i64;
            if left >= 16 {
                match src {
                    Some(_) => {
                        self.e(enc::pair(true, Idx::Offset, Rt::X(AT), Rt::X(S2), s_base, o));
                        self.e(enc::pair(false, Idx::Offset, Rt::X(AT), Rt::X(S2), d_base, o));
                    }
                    None => self.e(enc::pair(false, Idx::Offset, Rt::X(X::Zr), Rt::X(X::Zr), d_base, o)),
                }
                k += 16;
                continue;
            }
            let m = if left >= 8 {
                Mem::X
            } else if left >= 4 {
                Mem::W
            } else if left >= 2 {
                Mem::H
            } else {
                Mem::B
            };
            match src {
                Some(_) => {
                    self.e(enc::ls_uimm(Ls::Ldr(m), Rt::X(AT), s_base, o));
                    self.e(enc::ls_uimm(Ls::Str(m), Rt::X(AT), d_base, o));
                }
                None => self.e(enc::ls_uimm(Ls::Str(m), Rt::X(X::Zr), d_base, o)),
            }
            k += m.bytes() as u32;
        }
    }

    fn cond_branch(&mut self, c: Cond, then_: u32, else_: u32, next: u32) {
        if then_ == next {
            self.branch(Label::Block(else_), BrKind::Cond(c.invert()));
        } else {
            self.branch(Label::Block(then_), BrKind::Cond(c));
            if else_ != next {
                self.branch(Label::Block(else_), BrKind::B);
            }
        }
    }
}

/// Whether `k` defines a value from a call's result registers while further results of
/// that call are still unread: a call with several results, or a `CallResult`.
fn reads_call_results(m: &Module, k: &InstKind) -> bool {
    match k {
        InstKind::Call { func, .. } => !m.funcs[func.index()].sig.rets.is_empty(),
        // M6: a C call with two results (a 128-bit integer in x0/x1). Before M6 its results
        // always went through a stack slot; store-to-load forwarding exposed the omission.
        InstKind::CallExtern { ext, .. } => !m.externs[ext.index()].sig.rets.is_empty(),
        InstKind::CallIndirect { sig, .. } => !m.sigs[sig.index()].rets.is_empty(),
        InstKind::CallResult { .. } => true,
        _ => false,
    }
}

/// Bound on the bit matrices of the local dataflow analyses (blocks × locals); larger
/// functions keep the cheaper conservative rules.
const DA_LIMIT_BITS: usize = oir::opt::DA_LIMIT_BITS;

/// Definite assignment (M6), shared with the OIR cleanup: see
/// [`oir::opt::read_before_write`].
fn maybe_read_first(f: &Func, nparams: usize, read_first: &mut [bool], sc: &mut Scratch) -> bool {
    oir::opt::read_before_write(f, nparams, read_first, &mut sc.da)
}

/// Frames larger than this many bytes are probed page by page in the prologue.
const PROBE_MIN: u32 = 4096;

/// Error text of a single-pass layout whose conditional branch is out of range; the
/// function is then compiled again with the far-branch layout.
const RELAX: &str = "\0relax";

fn succs(t: &Term) -> [Option<usize>; 2] {
    match *t {
        Term::Jump(a) => [Some(a.index()), None],
        Term::Br { then_, else_, .. } => [Some(then_.index()), Some(else_.index())],
        _ => [None, None],
    }
}

fn set_bit(set: &mut [u64], l: usize) {
    set[l / 64] |= 1 << (l % 64);
}

fn clear_bit(set: &mut [u64], l: usize) {
    set[l / 64] &= !(1 << (l % 64));
}

/// The locals live just after block `b` (the union of its successors' live-in sets).
fn live_out(f: &Func, b: usize, words: usize, live_in: &[u64], out: &mut [u64]) {
    out.iter_mut().for_each(|w| *w = 0);
    for s in succs(&f.blocks[b].term).into_iter().flatten() {
        for w in 0..words {
            out[w] |= live_in[s * words + w];
        }
    }
}

/// Backward liveness of locals over the CFG (M6): `live_in` gets a bit set of `words`
/// words per block. The caller checks the size against [`DA_LIMIT_BITS`].
fn local_live_in(f: &Func, words: usize, live_in: &mut Vec<u64>, sc: &mut Scratch) {
    let nb = f.blocks.len();
    // gen: read before written in the block; kill: written in the block.
    let mut gen_ = reuse(&mut sc.da_gen, nb * words, 0u64);
    let mut kill = reuse(&mut sc.lv_kill, nb * words, 0u64);
    for (b, blk) in f.blocks.iter().enumerate() {
        let (g, k) = (&mut gen_[b * words..(b + 1) * words], &mut kill[b * words..(b + 1) * words]);
        for inst in f.insts_of(blk) {
            match inst.kind {
                InstKind::LocalGet(l) if k[l.index() / 64] & (1 << (l.index() % 64)) == 0 => set_bit(g, l.index()),
                InstKind::LocalSet(l, _) => set_bit(k, l.index()),
                _ => {}
            }
        }
    }
    live_in.clear();
    live_in.resize(nb * words, 0);
    let mut out = reuse(&mut sc.da_cur, words, 0u64);
    // Postorder (the reverse of `block_order`): a backward problem's fast order (M6.5).
    oir::opt::block_order(f, &mut sc.da);
    let order = std::mem::take(&mut sc.da.order);
    let mut changed = true;
    while changed {
        changed = false;
        for &b in order.iter().rev() {
            let b = b as usize;
            live_out(f, b, words, live_in, &mut out);
            for w in 0..words {
                let v = gen_[b * words + w] | (out[w] & !kill[b * words + w]);
                if v != live_in[b * words + w] {
                    live_in[b * words + w] = v;
                    changed = true;
                }
            }
        }
    }
    give(&mut sc.da.order, order);
    give(&mut sc.da_gen, gen_);
    give(&mut sc.lv_kill, kill);
    give(&mut sc.da_cur, out);
}

/// Which locals are live across a call (M6): a backward walk through each block with a
/// call point, marking the locals live just after it. Call points are the instructions
/// after which caller-saved registers are clobbered: calls and thread-local address
/// computations.
fn locals_crossing_calls(m: &Module, f: &Func, words: usize, live_in: &[u64], crossing: &mut [bool], sc: &mut Scratch) {
    let is_call = |k: &InstKind| matches!(k, InstKind::Call { .. } | InstKind::CallExtern { .. } | InstKind::CallIndirect { .. }) || is_tls_addr(m, k);
    let mut out = reuse(&mut sc.da_cur, words, 0u64);
    // Locals live across some call, as a bit set (one OR per call, M6.5: was a loop over
    // every local at every call).
    let mut across = reuse(&mut sc.lv_across, words, 0u64);
    for (b, blk) in f.blocks.iter().enumerate() {
        let insts = f.insts_of(blk);
        if !insts.iter().any(|i| is_call(&i.kind)) {
            continue;
        }
        live_out(f, b, words, live_in, &mut out);
        for inst in insts.iter().rev() {
            match inst.kind {
                InstKind::LocalSet(l, _) => clear_bit(&mut out, l.index()),
                InstKind::LocalGet(l) => set_bit(&mut out, l.index()),
                ref k if is_call(k) => {
                    for (a, o) in across.iter_mut().zip(&out) {
                        *a |= o;
                    }
                }
                _ => {}
            }
        }
    }
    for (l, c) in crossing.iter_mut().enumerate() {
        if across[l / 64] & (1 << (l % 64)) != 0 {
            *c = true;
        }
    }
    give(&mut sc.lv_across, across);
    give(&mut sc.da_cur, out);
}

/// Interference of locals (M6.5), for sharing homes: `rows[l]` gets the locals live where
/// `l` is written. Two locals interfere if either is in the other's row.
///
/// The ranges are those of the code generator, not just of the reads and writes:
/// * a `LocalGet` result may name the local's home until its last use in the block (an
///   alias), so a use of the result counts as a read of the local;
/// * the value of `LocalSet(l, v)` may be computed straight into `l`'s home (coalescing),
///   so `l` is written where `v` is defined, and live from there to the set;
/// * the prologue writes every parameter and every local it zeroes: these all interfere
///   with each other and with the locals live on entry.
fn local_interference(f: &Func, nparams: usize, zeroed: &[bool], words: usize, live_in: &[u64], rows: &mut [u64], sc: &mut Scratch) {
    let nl = f.locals.len();
    let mut src = reuse(&mut sc.src_local, f.value_types.len(), 0u32);
    for inst in &f.insts {
        if let (InstKind::LocalGet(l), Some(r)) = (inst.kind, inst.result) {
            src[r.index()] = l.0 + 1;
        }
    }
    let mut live = reuse(&mut sc.lv_live, words, 0u64);
    // Pending coalescing candidates, walking backwards: (value, local, whether the local's
    // old value is read between the value's definition and the set).
    let mut pend = reuse(&mut sc.pend, 0, (0u32, 0u32, false));
    let row_or = |rows: &mut [u64], l: usize, live: &[u64]| {
        for w in 0..words {
            rows[l * words + w] |= live[w];
        }
    };
    for (b, blk) in f.blocks.iter().enumerate() {
        live_out(f, b, words, live_in, &mut live);
        // A read of local `l`: live, and any pending set of `l` cannot be coalesced (M6.5
        // final audit: codegen then keeps the old value in the home until this read).
        let read_local = |live: &mut [u64], pend: &mut [(u32, u32, bool)], l: usize| {
            set_bit(live, l);
            for e in pend.iter_mut().filter(|e| e.1 as usize == l) {
                e.2 = true;
            }
        };
        let read = |live: &mut [u64], pend: &mut [(u32, u32, bool)], v: ValueId| {
            if src[v.index()] != 0 {
                read_local(live, pend, (src[v.index()] - 1) as usize);
            }
        };
        pend.clear();
        match &blk.term {
            Term::Br { cond: v, .. } | Term::Ret(Some(v)) => read(&mut live, &mut pend, *v),
            Term::RetN(a) => f.args(*a).iter().for_each(|&v| read(&mut live, &mut pend, v)),
            _ => {}
        }
        for inst in f.insts_of(blk).iter().rev() {
            if let Some(r) = inst.result {
                // Writes of locals whose value this instruction computes.
                let mut k = 0;
                while k < pend.len() {
                    if pend[k].0 == r.0 {
                        // The set may be coalesced into this definition: `l` is written
                        // here. Its old value is dead above unless it is read in between
                        // (then there is no coalescing and the write is at the set).
                        let (_, l, was_read) = pend[k];
                        row_or(rows, l as usize, &live);
                        if !was_read {
                            clear_bit(&mut live, l as usize);
                        }
                        pend.swap_remove(k);
                    } else {
                        k += 1;
                    }
                }
            }
            match inst.kind {
                InstKind::LocalSet(l, v) => {
                    row_or(rows, l.index(), &live);
                    set_bit(&mut live, l.index());
                    pend.push((v.0, l.0, false));
                }
                InstKind::LocalGet(l) => read_local(&mut live, &mut pend, l.index()),
                _ => {}
            }
            operands(f, &inst.kind, |v| read(&mut live, &mut pend, v));
        }
        assert!(pend.is_empty(), "a local set to a value defined in another block");
        if b == 0 {
            // The prologue's writes, at entry.
            for (l, &z) in zeroed.iter().enumerate() {
                if z || l < nparams {
                    set_bit(&mut live, l);
                }
            }
            for l in 0..nl {
                if bit_of(&live, l) {
                    row_or(rows, l, &live);
                }
            }
        }
    }
    give(&mut sc.src_local, src);
    give(&mut sc.lv_live, live);
    give(&mut sc.pend, pend);
}

fn bit_of(set: &[u64], l: usize) -> bool {
    set[l / 64] & (1 << (l % 64)) != 0
}

/// Compile one function. Conditional branches (`b.cond`, `cbz`) reach ±1 MiB; when one
/// does not, the function is compiled again in the far-branch layout (branch
/// relaxation, M6). `force_far` selects that layout from the start (tests).
pub fn compile(m: &Module, f: &Func, mode: Mode, sc: &mut Scratch) -> Result<FuncCode, String> {
    match compile_layout(m, f, mode, sc, sc.force_far) {
        Err(e) if e == RELAX => compile_layout(m, f, mode, sc, true),
        r => r,
    }
}

fn compile_layout(m: &Module, f: &Func, mode: Mode, sc: &mut Scratch, far: bool) -> Result<FuncCode, String> {
    let nv = f.value_types.len();
    let nl = f.locals.len();
    let nparams = f.sig.params.len();
    let mut cg = Cg {
        m,
        f,
        mode,
        code: reuse(&mut sc.code, 0, 0),
        err: None,
        relocs: reuse(&mut sc.relocs, 0, (0, RelocKind::Branch26, Sym::Func(0))),
        fixups: reuse(&mut sc.fixups, 0, (0, Label::Trap, BrKind::B)),
        block_pos: reuse(&mut sc.block_pos, f.blocks.len(), 0),
        far,
        trap_used: false,
        outgoing: 0,
        fb: X::Sp,
        home: reuse(&mut sc.home, nl, Loc::Unset),
        slot_off: reuse(&mut sc.slot_off, 0, 0),
        slot_used: reuse(&mut sc.slot_used, f.slots.len(), false),
        slot_top: 0,
        slot_max: 0,
        free_slots: reuse(&mut sc.free_slots, 0, 0),
        free_slots16: Vec::new(),
        used_callee_g: 0,
        used_callee_f: 0,
        pool_g: 0,
        pool_f: 0,
        free_g: 0,
        free_f: 0,
        loc: reuse(&mut sc.loc, nv, Loc::Unset),
        owned: reuse(&mut sc.owned, nv, false),
        uses: reuse(&mut sc.uses, nv, 0),
        last_use: reuse(&mut sc.last_use, nv, 0),
        def_pos: reuse(&mut sc.def_pos, nv, 0),
        crosses: reuse(&mut sc.crosses, nv, false),
        alias_ok: reuse(&mut sc.alias_ok, nv, false),
        coalesce: reuse(&mut sc.coalesce, nv, None),
        hint: reuse(&mut sc.hint, nv, None),
        holder_g: [0; 32],
        holder_f: [0; 32],
        cur_block: 0,
        nu_built: false,
        use_off: reuse(&mut sc.use_off, nv, 0),
        use_pos: std::mem::take(&mut sc.use_pos),
        evictions: 0,
        gen_: 0,
        tag_a: reuse(&mut sc.tag_a, nl, (0, 0)),
        tag_b: reuse(&mut sc.tag_b, nl, (0, 0)),
        alias_until: reuse(&mut sc.alias_until, nl, (0, 0)),
        calls: std::mem::take(&mut sc.calls),
        tys: std::mem::take(&mut sc.tys),
        locs: std::mem::take(&mut sc.locs),
        call_rets: Vec::new(),
        ops: std::mem::take(&mut sc.ops),
    };

    // ---- function-wide pre-pass: calls, outgoing area, local weights.
    // `has_calls` counts only calls that may return (M6). In a block that ends in
    // `unreachable` (a failed bounds check's runtime report, a call to a `-> !` procedure),
    // the last call is the one that never comes back, if no local is read after it; it
    // is cold. Earlier calls in that block do return and count. A function whose only
    // calls are cold keeps the leaf register assignment.
    let mut has_calls = false;
    let mut outgoing = 0u32;
    let mut depth = reuse(&mut sc.depth, f.blocks.len(), 0u32);
    for (bi, blk) in f.blocks.iter().enumerate() {
        let targets: &[oir::BlockId] = match &blk.term {
            Term::Jump(t) => std::slice::from_ref(t),
            Term::Br { then_, else_, .. } => &[*then_, *else_][..],
            _ => &[],
        };
        // Back edge t <= bi: every block in [t, bi] is inside a loop.
        for t in targets {
            if t.index() <= bi {
                for d in &mut depth[t.index()..=bi] {
                    *d += 1;
                }
            }
        }
        let insts = f.insts_of(blk);
        let cold = if matches!(blk.term, Term::Unreachable) {
            let is_call = |k: &InstKind| matches!(k, InstKind::Call { .. } | InstKind::CallExtern { .. } | InstKind::CallIndirect { .. });
            let last = insts.iter().rposition(|i| is_call(&i.kind));
            last.filter(|&c| !insts[c..].iter().any(|i| matches!(i.kind, InstKind::LocalGet(_))))
        } else {
            None
        };
        for (ii, inst) in insts.iter().enumerate() {
            if let InstKind::SlotAddr(sl) = inst.kind {
                cg.slot_used[sl.index()] = true;
            }
            if is_tls_addr(m, &inst.kind) {
                has_calls = true;
                continue;
            }
            let (sig, args, fixed) = match &inst.kind {
                InstKind::Call { func, args } => {
                    let args = f.args(*args);
                    (&m.funcs[func.index()].sig, args, args.len())
                }
                InstKind::CallExtern { ext, args, fixed } => {
                    let x = &m.externs[ext.index()];
                    let args = f.args(*args);
                    (&x.sig, args, if x.variadic { *fixed as usize } else { args.len() })
                }
                InstKind::CallIndirect { sig, args, .. } => {
                    let args = f.args(*args);
                    (&m.sigs[sig.index()], args, args.len())
                }
                _ => continue,
            };
            has_calls |= cold != Some(ii);
            cg.tys.clear();
            cg.tys.extend(args.iter().map(|a| f.value_types[a.index()]));
            let stack = assign_args_into(sig, &cg.tys, fixed, &mut cg.locs);
            outgoing = outgoing.max(stack);
        }
    }
    cg.outgoing = align(outgoing, 16);
    cg.slot_top = cg.outgoing;

    let mut weight = reuse(&mut sc.weight, nl, 0u64);
    for w in &mut weight[..nparams] {
        *w += 1;
    }
    for (bi, blk) in f.blocks.iter().enumerate() {
        let w = 8u64.pow(depth[bi].min(5));
        for inst in f.insts_of(blk) {
            if let InstKind::LocalGet(l) | InstKind::LocalSet(l, _) = inst.kind {
                weight[l.index()] += w;
            }
        }
    }

    // ---- locals the prologue zeroes (before the homes, M6.5: they are written at entry).
    let mut read_first = reuse(&mut sc.read_first, nl, false);
    {
        // The cheap rule: a local read in the entry block before it is written there, or
        // read in any other block and never written in the entry block.
        let mut written = reuse(&mut sc.written, nl, false);
        for inst in f.block_insts(0) {
            match inst.kind {
                InstKind::LocalGet(l) if !written[l.index()] => read_first[l.index()] = true,
                InstKind::LocalSet(l, _) => written[l.index()] = true,
                _ => {}
            }
        }
        // Reads in other blocks of locals never written in the entry block, unless the
        // read's own block wrote the local before it (M6.5: a per-block stamp; such a read
        // always sees that write, so it never needs the data-flow analysis below).
        let mut stamp = reuse(&mut sc.wstamp, nl, 0u32);
        for (bi, blk) in f.blocks.iter().enumerate().skip(1) {
            for inst in f.insts_of(blk) {
                match inst.kind {
                    InstKind::LocalGet(l) if !written[l.index()] && stamp[l.index()] != bi as u32 => read_first[l.index()] = true,
                    InstKind::LocalSet(l, _) => stamp[l.index()] = bi as u32,
                    _ => {}
                }
            }
        }
        give(&mut sc.wstamp, stamp);
        give(&mut sc.written, written);
    }
    // Fast mode (M6): when that rule would zero some non-parameter local, the
    // definite-assignment analysis decides instead (it zeroes a subset).
    if mode == Mode::Fast && read_first[nparams.min(nl)..].iter().any(|&r| r) {
        let mut exact = reuse(&mut sc.read_first_da, nl, false);
        if maybe_read_first(f, nparams, &mut exact, sc) {
            std::mem::swap(&mut read_first, &mut exact);
        }
        give(&mut sc.read_first_da, exact);
    }
    // ---- local homes.
    // Two pools per class: callee-saved registers keep their value across calls;
    // caller-saved ones cost nothing to use but are clobbered by calls. In a function with
    // calls, a local that is live across no call (M6: liveness below) may take a
    // caller-saved home; the others take callee-saved homes or slots.
    let (mut callee_g, mut callee_f, cap_callee_g, cap_callee_f, mut caller_g, mut caller_f, cap_caller_g, cap_caller_f) = match (mode, has_calls) {
        (Mode::Baseline, _) => (0, 0, 0, 0, 0, 0, 0, 0),
        (Mode::Fast, true) => (G_CALLEE, F_CALLEE, 8, 6, G_CALLER & 0x0e00, F_CALLER & 0x003f_0000, 3, 6),
        // Leaf: caller-saved registers first (no save cost); keep some for values.
        (Mode::Fast, false) => (G_CALLEE, 0, 10, 0, G_CALLER & 0x0e00, F_CALLER & 0x01ff_0000, 3, 9),
    };
    // `alloca` moves sp: slots are addressed from x28, a copy of sp taken in the prologue
    // (M7), so x28 is reserved (and saved) in such a function.
    if f.insts.iter().any(|i| matches!(i.kind, InstKind::Alloca { .. })) {
        cg.fb = X::R(28);
        callee_g &= !(1 << 28);
    }
    let mut order = reuse(&mut sc.order, 0, 0usize);
    // `V128` locals (M7.5) always live in 16-byte stack homes.
    order.extend((0..nl).filter(|&l| weight[l] >= 2 && f.locals[l] != Ty::V128));
    order.sort_by(|&a, &b| weight[b].cmp(&weight[a]).then(a.cmp(&b)));
    // Liveness of locals (bit sets per block): for the call-crossing rule (M6) and, when
    // more locals want a register than there are home registers, for sharing homes between
    // locals that are never live at the same time (M6.5).
    let words = nl.div_ceil(64);
    let leaf = !has_calls;
    let (int_cap, float_cap) = if leaf { (cap_callee_g, cap_caller_f) } else { (cap_callee_g + cap_caller_g, cap_callee_f + cap_caller_f) };
    let n_float = order.iter().filter(|&&l| f.locals[l].is_float()).count();
    let pressure = order.len() - n_float > int_cap || n_float > float_cap || sc.force_share;
    let fits = f.blocks.len() * words * 64 <= DA_LIMIT_BITS;
    let mut live_in = std::mem::take(&mut sc.da_out);
    let have_live = mode == Mode::Fast && (has_calls || pressure) && fits && {
        local_live_in(f, words, &mut live_in, sc);
        true
    };
    let mut crossing = reuse(&mut sc.crossing, nl, has_calls);
    if have_live && has_calls {
        crossing.iter_mut().for_each(|c| *c = false);
        locals_crossing_calls(m, f, words, &live_in, &mut crossing, sc);
    }
    let share = have_live && pressure && nl * words * 64 <= DA_LIMIT_BITS;
    let mut rows = reuse(&mut sc.lv_rows, if share { nl * words } else { 0 }, 0u64);
    if share {
        local_interference(f, nparams, &read_first, words, &live_in, &mut rows, sc);
    }
    give(&mut sc.da_out, live_in);
    // Home groups (M6.5): the locals sharing one home, as two bit sets per group (the
    // members, and the union of their interference rows).
    let mut grp_home = reuse(&mut sc.grp_home, 0, Loc::Unset);
    let mut grp_bits = reuse(&mut sc.grp_bits, 0, 0u64);
    let bit = |set: &[u64], l: usize| set[l / 64] & (1 << (l % 64)) != 0;
    // May local `l` join group `g`: no member interferes with it, either way round.
    let joins = |grp_bits: &[u64], g: usize, l: usize| {
        let (mem, conf) = (&grp_bits[2 * g * words..(2 * g + 1) * words], &grp_bits[(2 * g + 1) * words..(2 * g + 2) * words]);
        !bit(conf, l) && rows[l * words..(l + 1) * words].iter().zip(mem).all(|(a, b)| a & b == 0)
    };
    let join = |grp_bits: &mut [u64], g: usize, l: usize| {
        grp_bits[2 * g * words + l / 64] |= 1 << (l % 64);
        for w in 0..words {
            grp_bits[(2 * g + 1) * words + w] |= rows[l * words + w];
        }
    };
    let (mut ng, mut nf, mut ng_caller, mut nf_caller) = (0, 0, 0, 0);
    // Leaf functions: the caller-saved homes count against the one cap of 10 (as before M6).
    for &l in &order {
        let t = f.locals[l];
        if share {
            // An existing register home this local may share: a caller-saved one only if
            // the local is live across no call.
            let fl = t.is_float();
            let ok = |h: Loc| match h {
                Loc::G(r) if !fl => !crossing[l] || (1 << r) & (G_CALLER) == 0,
                Loc::F(r) if fl => !crossing[l] || (1 << r) & (F_CALLER) == 0,
                _ => false,
            };
            if let Some(g) = (0..grp_home.len()).find(|&g| ok(grp_home[g]) && joins(&grp_bits, g, l)) {
                join(&mut grp_bits, g, l);
                cg.home[l] = grp_home[g];
                continue;
            }
        }
        let take = |avail: &mut u32| {
            let r = avail.trailing_zeros() as u8;
            *avail &= !(1 << r);
            r
        };
        if t.is_float() {
            if !crossing[l] && nf_caller < cap_caller_f && caller_f != 0 {
                cg.home[l] = Loc::F(take(&mut caller_f));
                nf_caller += 1;
            } else if nf < cap_callee_f && callee_f != 0 {
                let r = take(&mut callee_f);
                cg.home[l] = Loc::F(r);
                cg.used_callee_f |= 1 << r;
                nf += 1;
            }
        } else if !crossing[l] && ng_caller < cap_caller_g && caller_g != 0 && (!leaf || ng + ng_caller < cap_callee_g) {
            cg.home[l] = Loc::G(take(&mut caller_g));
            ng_caller += 1;
        } else if (if leaf { ng + ng_caller } else { ng }) < cap_callee_g && callee_g != 0 {
            let r = take(&mut callee_g);
            cg.home[l] = Loc::G(r);
            cg.used_callee_g |= 1 << r;
            ng += 1;
        }
        if share && cg.home[l] != Loc::Unset {
            grp_home.push(cg.home[l]);
            grp_bits.resize(grp_bits.len() + 2 * words, 0);
            join(&mut grp_bits, grp_home.len() - 1, l);
        }
    }
    give(&mut sc.crossing, crossing);
    let first_slot_grp = grp_home.len();
    for l in 0..nl {
        // Locals that are never accessed (e.g. an unused context parameter) get no home.
        if cg.home[l] == Loc::Unset && weight[l] > (l < nparams) as u64 && f.locals[l] == Ty::V128 {
            cg.slot_top = align(cg.slot_top, 16);
            cg.home[l] = Loc::Slot(cg.slot_top);
            cg.slot_top += 16;
            continue;
        }
        if cg.home[l] == Loc::Unset && weight[l] > (l < nparams) as u64 {
            // A stack home another local without a register already has, if they never
            // interfere (M6.5; the most recent few, to bound the search).
            if share {
                let lo = grp_home.len().saturating_sub(32).max(first_slot_grp);
                if let Some(g) = (lo..grp_home.len()).rev().find(|&g| joins(&grp_bits, g, l)) {
                    join(&mut grp_bits, g, l);
                    cg.home[l] = grp_home[g];
                    continue;
                }
            }
            cg.home[l] = Loc::Slot(cg.slot_top);
            cg.slot_top += 8;
            if share {
                grp_home.push(cg.home[l]);
                grp_bits.resize(grp_bits.len() + 2 * words, 0);
                join(&mut grp_bits, grp_home.len() - 1, l);
            }
        }
    }
    give(&mut sc.grp_home, grp_home);
    give(&mut sc.grp_bits, grp_bits);
    give(&mut sc.lv_rows, rows);
    // Stack slots (memory objects) above the local homes, each at its alignment.
    let mut top = cg.slot_top as u64;
    for (k, sl) in f.slots.iter().enumerate() {
        // Fast mode (M6): a slot whose address is never taken (its accesses were all
        // removed by `oir::opt`) gets no frame space.
        if mode == Mode::Fast && !cg.slot_used[k] {
            cg.slot_off.push(0);
            continue;
        }
        let o = top.div_ceil(sl.align.max(1) as u64) * sl.align.max(1) as u64;
        cg.slot_off.push(o.min(u32::MAX as u64) as u32);
        top = o + sl.size as u64;
    }
    if top.div_ceil(16) * 16 >= FRAME_LIMIT as u64 {
        return Err(format!("{}: stack frame of at least {} bytes exceeds the native backend's limit (16 MiB)", f.name, top.div_ceil(16) * 16));
    }
    cg.slot_top = align(top as u32, 8);
    cg.slot_max = cg.slot_top;
    let homes_end = cg.slot_top;
    let homes_g: u32 = cg.home.iter().filter_map(|h| if let Loc::G(r) = h { Some(1u32 << r) } else { None }).fold(0, |a, b| a | b);
    let homes_f: u32 = cg.home.iter().filter_map(|h| if let Loc::F(r) = h { Some(1u32 << r) } else { None }).fold(0, |a, b| a | b);
    if mode == Mode::Fast {
        cg.pool_g = (G_CALLER | G_CALLEE) & !homes_g;
        if cg.fb != X::Sp {
            cg.pool_g &= !(1 << 28);
        }
        cg.pool_f = (F_CALLER | F_CALLEE) & !homes_f;
    }

    // ---- entry: parameters to their homes, zero-initialise locals that may be read first.
    let mut ptys = std::mem::take(&mut cg.tys);
    let mut plocs = std::mem::take(&mut cg.locs);
    ptys.clear();
    ptys.extend(f.sig.params.iter().map(|p| p.ty));
    assign_args_into(&f.sig, &ptys, ptys.len(), &mut plocs);
    for (k, pl) in plocs.iter().enumerate() {
        if weight[k] <= 1 {
            continue; // parameter never used
        }
        let t = ptys[k];
        let h = cg.home[k];
        match (*pl, h) {
            (ArgLoc::G(n), Loc::G(r)) => cg.e(enc::mov_reg(Sz::X, X::R(r), X::R(n))),
            (ArgLoc::G(8), Loc::Slot(off)) => {
                // `slot` may use x8 (AT) as its address temporary.
                cg.e(enc::mov_reg(Sz::X, S1, AT));
                cg.slot(false, Rt::X(S1), off);
            }
            (ArgLoc::G(n), Loc::Slot(off)) => cg.slot(false, Rt::X(X::R(n)), off),
            (ArgLoc::F(n), Loc::F(r)) => cg.e(enc::fmov_reg(Fsz::D, V(r), V(n))),
            (ArgLoc::F(n), Loc::Slot(off)) => cg.slot_t(false, Rt::V(V(n)), off, t),
            (ArgLoc::Stack(off), h) => {
                let o = 16 + off as i64;
                if t.is_simd_reg() {
                    let rt = if let Loc::F(r) = h { V(r) } else { F0 };
                    // Any offset (M6); AT (x8) is free: an indirect result address is
                    // parameter 0 and was moved out of x8 above.
                    cg.mem(Ls::Ldr(mem_of(t)), Rt::V(rt), FP, o);
                    if let Loc::Slot(s) = h {
                        cg.slot_t(false, Rt::V(F0), s, t);
                    }
                } else {
                    let rt = if let Loc::G(r) = h { X::R(r) } else { S0 };
                    cg.mem(Ls::Ldr(mem_of(t)), Rt::X(rt), FP, o);
                    if let Loc::Slot(s) = h {
                        cg.slot(false, Rt::X(S0), s);
                    }
                }
            }
            _ => cg.bug("parameter home mismatch"),
        }
    }
    cg.tys = ptys;
    cg.locs = plocs;
    for l in nparams..nl {
        if !read_first[l] {
            continue;
        }
        match cg.home[l] {
            Loc::G(r) => cg.e(enc::movw(MovW::Movz, Sz::X, X::R(r), 0, 0)),
            Loc::F(r) => cg.e(enc::fmov_from_gp(Fsz::D, V(r), X::Zr)),
            Loc::Slot(off) => {
                cg.slot(false, Rt::X(X::Zr), off);
                if f.locals[l] == Ty::V128 {
                    cg.slot(false, Rt::X(X::Zr), off + 8);
                }
            }
            _ => {}
        }
    }

    // ---- blocks.
    let nb = f.blocks.len() as u32;
    // Emission order (M6.5): in Fast mode, blocks that end in `unreachable` (a failed
    // check's report, a call that never returns) go after all the others, so the hot path
    // falls through its checks instead of branching around their reports. The entry block
    // stays first.
    let mut layout = reuse(&mut sc.layout, 0, 0u32);
    let cold = |b: usize| b != 0 && mode == Mode::Fast && matches!(f.blocks[b].term, Term::Unreachable);
    layout.extend((0..nb).filter(|&b| !cold(b as usize)));
    layout.extend((0..nb).filter(|&b| cold(b as usize)));
    for (pos, &bi) in layout.iter().enumerate() {
        let bi = bi as usize;
        let blk = &f.blocks[bi];
        cg.block_pos[bi] = cg.code.len() as u32;
        cg.free_g = cg.pool_g;
        cg.free_f = cg.pool_f;
        // Spill slots are block-local (values never cross blocks): reuse them per block.
        cg.free_slots.clear();
        cg.free_slots16.clear();
        cg.slot_top = homes_end;
        cg.cur_block = bi;
        cg.nu_built = false;
        let fused = cg.prepass(bi);
        let mut pending: Option<Cond> = None;
        for (i, inst) in f.insts_of(blk).iter().enumerate() {
            if Some(i) == fused {
                let c = match &inst.kind {
                    InstKind::Icmp { cc, ty, a, b } => {
                        let c = cg.icmp(*cc, *ty, *a, *b);
                        cg.release_dying(i, &[*a, *b]);
                        c
                    }
                    InstKind::Fcmp { cc, ty, a, b } => {
                        let c = cg.fcmp(*cc, *ty, *a, *b);
                        cg.release_dying(i, &[*a, *b]);
                        c
                    }
                    _ => unreachable!(),
                };
                pending = Some(c);
                continue;
            }
            cg.inst(i, &inst.kind, inst.result);
        }
        // The block emitted next (`nb`: none, the epilogue follows).
        let next = layout.get(pos + 1).copied().unwrap_or(nb);
        match &blk.term {
            Term::Jump(t) => {
                if t.0 != next {
                    cg.branch(Label::Block(t.0), BrKind::B);
                }
            }
            Term::Br { cond, then_, else_ } => {
                let c = match pending {
                    Some(c) => c,
                    None => match cg.loc[cond.index()] {
                        Loc::IConst(k) => {
                            let t = if k & 0xff != 0 { then_ } else { else_ };
                            if t.0 != next {
                                cg.branch(Label::Block(t.0), BrKind::B);
                            }
                            continue;
                        }
                        _ => {
                            let r = cg.use_g(*cond, S0);
                            cg.e(enc::logic_imm(Logic::Ands, Sz::W, X::Zr, r, 0xff));
                            Cond::Ne
                        }
                    },
                };
                cg.cond_branch(c, then_.0, else_.0, next);
            }
            Term::Ret(v) => {
                if let Some(v) = v {
                    let p = f.sig.ret.expect("verified");
                    if p.ty.is_simd_reg() {
                        cg.place_f(*v, V(0));
                    } else {
                        cg.place_g(*v, X::R(0), p.ext);
                    }
                }
                if next != nb {
                    cg.branch(Label::Epilogue, BrKind::B);
                }
            }
            Term::RetN(a) => {
                // Operands live in pool registers, slots or constants (argument-register
                // hints are only given to call arguments and `Ret` values), so the result
                // registers can be written in order.
                let (mut ng, mut nf) = (0u8, 0u8);
                for (&v, p) in f.args(*a).iter().zip(f.sig.results()) {
                    if p.ty.is_simd_reg() {
                        cg.place_f(v, V(nf));
                        nf += 1;
                    } else {
                        cg.place_g(v, X::R(ng), p.ext);
                        ng += 1;
                    }
                }
                if next != nb {
                    cg.branch(Label::Epilogue, BrKind::B);
                }
            }
            Term::Unreachable => cg.e(enc::brk(1)),
        }
    }
    give(&mut sc.layout, layout);
    // The frame limit is checked before reporting body errors: slots beyond it cannot be
    // addressed, so their (refused) encodings would otherwise surface as internal errors.
    // (Slots below the limit are always addressable; saves are added and checked below.)
    if align(cg.slot_max, 16) >= FRAME_LIMIT {
        let frame = align(cg.slot_max, 16);
        return Err(format!("{}: stack frame of at least {frame} bytes exceeds the native backend's limit (16 MiB)", f.name));
    }
    if let Some(e) = cg.err {
        return Err(e);
    }

    // ---- frame: callee-saved pairs below the frame record.
    if cg.fb != X::Sp {
        cg.used_callee_g |= 1 << 28;
    }
    let mut pairs: Vec<(Rt, Rt)> = Vec::new();
    let mut unwind = 0x0400_0000u32; // UNWIND_ARM64_MODE_FRAME
    for (k, r) in (19u8..=27).step_by(2).enumerate() {
        if cg.used_callee_g & (0b11 << r) != 0 {
            pairs.push((Rt::X(X::R(r + 1)), Rt::X(X::R(r))));
            unwind |= 1 << k;
        }
    }
    for (k, r) in (8u8..=14).step_by(2).enumerate() {
        if cg.used_callee_f & (0b11 << r) != 0 {
            pairs.push((Rt::V(V(r + 1)), Rt::V(V(r))));
            unwind |= 0x100 << k;
        }
    }
    let save = 16 * pairs.len() as u32;
    let frame = align(save + cg.slot_max, 16);
    if frame >= FRAME_LIMIT {
        return Err(format!("{}: stack frame of {frame} bytes exceeds the native backend's limit (16 MiB)", f.name));
    }
    let mut pro = reuse(&mut sc.pro, 0, 0);
    let mut err = None;
    let mut p = |r: Result<u32, enc::EncError>| match r {
        Ok(w) => pro.push(w),
        Err(e) => err = Some(e.to_string()),
    };
    p(enc::pair(false, Idx::Pre, Rt::X(FP), Rt::X(LR), X::Sp, -16));
    p(enc::mov_sp(FP, X::Sp));
    if frame > PROBE_MIN {
        // Stack probe (M6): touch each 4 KiB page of the new frame from the top down
        // before moving sp, so a frame larger than the guard page faults on the guard
        // instead of stepping over it (Apple Clang calls `___chkstk_darwin` for frames
        // above 4 KiB; official Odin `-o:none` does not probe). x16/x17 are free here.
        let pages = frame >> 12;
        p(enc::movw(enc::MovW::Movz, Sz::X, S1, pages & 0xffff, 0));
        if pages >> 16 != 0 {
            p(enc::movw(enc::MovW::Movk, Sz::X, S1, pages >> 16, 1));
        }
        p(enc::mov_sp(S0, X::Sp));
        p(enc::sub_imm(Sz::X, S0, S0, 1, true));
        p(enc::ls_uimm(enc::Ls::Str(enc::Mem::X), Rt::X(X::Zr), S0, 0));
        p(enc::subs_imm(Sz::X, S1, S1, 1, false));
        p(enc::b_cond(Cond::Ne, -12));
    }
    if frame >> 12 != 0 {
        p(enc::sub_imm(Sz::X, X::Sp, X::Sp, frame >> 12, true));
    }
    if frame & 0xfff != 0 {
        p(enc::sub_imm(Sz::X, X::Sp, X::Sp, frame & 0xfff, false));
    }
    for (k, (a, b)) in pairs.iter().enumerate() {
        p(enc::pair(false, Idx::Offset, *a, *b, FP, -16 * (k as i64 + 1)));
    }
    if cg.fb != X::Sp {
        p(enc::mov_sp(cg.fb, X::Sp));
    }
    let mut epi = reuse(&mut sc.epi, 0, 0);
    let mut q = |r: Result<u32, enc::EncError>| match r {
        Ok(w) => epi.push(w),
        Err(e) => err = Some(e.to_string()),
    };
    for (k, (a, b)) in pairs.iter().enumerate() {
        q(enc::pair(true, Idx::Offset, *a, *b, FP, -16 * (k as i64 + 1)));
    }
    q(enc::mov_sp(X::Sp, FP));
    q(enc::pair(true, Idx::Post, Rt::X(FP), Rt::X(LR), X::Sp, 16));
    q(enc::ret(LR));
    if let Some(e) = err {
        return Err(format!("{}: internal error in frame: {e}", f.name));
    }

    // ---- assemble: prologue ++ body ++ epilogue ++ [trap], resolve branches.
    let base = pro.len();
    let body_len = cg.code.len();
    let mut words = reuse(&mut sc.words, 0, 0);
    words.extend_from_slice(&pro);
    words.extend_from_slice(&cg.code);
    let epi_pos = words.len();
    words.extend_from_slice(&epi);
    let trap_pos = words.len();
    if cg.trap_used {
        words.push(enc::brk(1).expect("valid"));
    }
    let mut relax = false;
    for &(at, label, kind) in &cg.fixups {
        let from = base + at;
        let to = match label {
            Label::Block(b) => base + cg.block_pos[b as usize] as usize,
            Label::Epilogue => epi_pos,
            Label::Trap => trap_pos,
        };
        let off = (to as i64 - from as i64) * 4;
        let w = match kind {
            BrKind::B => enc::b(off),
            BrKind::Cond(c) => enc::b_cond(c, off),
            BrKind::Cbz(s, r) => enc::cbz(s, r, off),
        };
        match w {
            Ok(w) => words[from] = w,
            Err(_) if !cg.far && !matches!(kind, BrKind::B) => {
                relax = true;
                break;
            }
            Err(e) => return Err(format!("{}: {e} (function too large for the far-branch layout)", f.name)),
        }
    }
    assert_eq!(epi_pos, base + body_len, "epilogue not at the end of the body");
    let mut relocs = reuse(&mut sc.out_relocs, 0, (0, RelocKind::Branch26, Sym::Func(0)));
    relocs.extend(cg.relocs.iter().map(|&(off, k, s)| (off + 4 * base as u32, k, s)));
    give(&mut sc.pro, pro);
    give(&mut sc.epi, epi);
    give(&mut sc.code, cg.code);
    give(&mut sc.relocs, cg.relocs);
    give(&mut sc.fixups, cg.fixups);
    give(&mut sc.block_pos, cg.block_pos);
    give(&mut sc.home, cg.home);
    give(&mut sc.slot_off, cg.slot_off);
    give(&mut sc.slot_used, cg.slot_used);
    give(&mut sc.free_slots, cg.free_slots);
    let evictions = cg.evictions;
    give(&mut sc.loc, cg.loc);
    give(&mut sc.owned, cg.owned);
    give(&mut sc.uses, cg.uses);
    give(&mut sc.last_use, cg.last_use);
    give(&mut sc.def_pos, cg.def_pos);
    give(&mut sc.crosses, cg.crosses);
    give(&mut sc.alias_ok, cg.alias_ok);
    give(&mut sc.coalesce, cg.coalesce);
    give(&mut sc.hint, cg.hint);
    give(&mut sc.use_off, cg.use_off);
    give(&mut sc.use_pos, cg.use_pos);
    give(&mut sc.tag_a, cg.tag_a);
    give(&mut sc.tag_b, cg.tag_b);
    give(&mut sc.alias_until, cg.alias_until);
    give(&mut sc.calls, cg.calls);
    give(&mut sc.tys, cg.tys);
    give(&mut sc.locs, cg.locs);
    give(&mut sc.ops, cg.ops);
    give(&mut sc.depth, depth);
    give(&mut sc.weight, weight);
    give(&mut sc.order, order);
    give(&mut sc.read_first, read_first);
    if relax {
        // Retried in the far-branch layout, with every buffer handed back (M6.5: the early
        // return skipped them, M6 audit finding 6).
        give(&mut sc.words, words);
        give(&mut sc.out_relocs, relocs);
        return Err(RELAX.into());
    }
    check_relocs(&words, &relocs).map_err(|e| format!("{}: {e}", f.name))?;
    Ok(FuncCode { words, relocs, unwind, evictions })
}

// ------------------------------------------------------------ atomics (M7)
//
// AArch64 selection as LLVM's for an ARMv8.1 target with LSE (Apple M1 and later): a relaxed
// load or store is a plain one (aligned, so single-copy atomic); an acquiring load is `ldar`
// and a releasing store `stlr`; a read-modify-write is one LSE instruction (`ldadd`, `ldclr`
// for and, `ldset`, `ldeor`, `swp`; sub adds the negation, and clears the complement) with
// the `a`/`l` suffixes the ordering asks for; nand, which LSE lacks, is a `cas` loop; a
// compare-exchange is `cas`. Every sequence writes its destination only in its last
// instruction (the module rule), computing into S0 first.
impl Cg<'_> {
    /// The address register for an atomic access at `ptr` (no offset; never ZR).
    fn atomic_base(&mut self, ptr: ValueId) -> X {
        self.use_g_nz(ptr, S1)
    }

    /// Move the S0 result of `r` into its destination and finish it.
    fn atomic_result(&mut self, i: usize, r: ValueId, ty: Ty) {
        let d = self.dst_g(i, r);
        if d != S0 {
            self.e(enc::mov_reg(sz(ty), d, S0));
        }
        self.fin(r);
    }

    fn atomic_load(&mut self, i: usize, r: ValueId, ty: Ty, ptr: ValueId, order: AtomicOrder) {
        if !order.acquires() {
            let (base, o) = self.addr_of(ptr, 0, ty.bytes() as i64, S1);
            self.mem(Ls::Ldr(mem_of(ty)), Rt::X(S0), base, o);
        } else {
            let base = self.atomic_base(ptr);
            self.e(enc::ldar(ty.bytes(), S0, base));
        }
        self.release_dying(i, &[ptr]);
        self.atomic_result(i, r, ty);
    }

    fn atomic_store(&mut self, i: usize, ty: Ty, ptr: ValueId, val: ValueId, order: AtomicOrder) {
        let v = self.use_g(val, S0);
        if !order.releases() {
            let (base, o) = self.addr_of(ptr, 0, ty.bytes() as i64, S1);
            self.mem(Ls::Str(mem_of(ty)), Rt::X(v), base, o);
        } else {
            let base = self.atomic_base(ptr);
            self.e(enc::stlr(ty.bytes(), v, base));
        }
        self.release_dying(i, &[ptr, val]);
    }

    #[allow(clippy::too_many_arguments)]
    fn atomic_rmw(&mut self, i: usize, r: ValueId, op: RmwOp, ty: Ty, ptr: ValueId, val: ValueId, order: AtomicOrder) {
        let (acq, rel, n) = (order.acquires(), order.releases(), ty.bytes());
        let base = self.atomic_base(ptr);
        if op == RmwOp::Nand {
            // old = *p; loop { new = ~(old & v); seen = cas(p, old, new); if seen == old break; old = seen }
            self.e(enc::ls_uimm(Ls::Ldr(mem_of(ty)), Rt::X(S0), base, 0));
            let top = self.code.len();
            let v = self.use_g(val, S2);
            self.e(enc::logic_reg(Logic::And, sz(ty), AT, S0, v, Shift::Lsl, 0));
            self.e(enc::logic_reg(Logic::Orn, sz(ty), AT, X::Zr, AT, Shift::Lsl, 0));
            self.e(enc::mov_reg(Sz::X, S2, S0));
            self.e(enc::cas(n, acq, rel, S0, AT, base));
            self.e(enc::cmp_reg(sz(ty), S0, S2));
            let back = (top as i64 - self.code.len() as i64) * 4;
            self.e(enc::b_cond(Cond::Ne, back));
        } else {
            let v = self.use_g(val, S2);
            let (lop, rs) = match op {
                RmwOp::Add => (Lse::Add, v),
                RmwOp::Sub => {
                    self.e(enc::neg(sz(ty), S2, v));
                    (Lse::Add, S2)
                }
                RmwOp::And => {
                    self.e(enc::logic_reg(Logic::Orn, sz(ty), S2, X::Zr, v, Shift::Lsl, 0));
                    (Lse::Clr, S2)
                }
                RmwOp::Or => (Lse::Set, v),
                RmwOp::Xor => (Lse::Eor, v),
                RmwOp::Xchg => (Lse::Swp, v),
                RmwOp::Nand => unreachable!(),
            };
            self.e(enc::lse(lop, n, acq, rel, rs, S0, base));
        }
        self.release_dying(i, &[ptr, val]);
        self.atomic_result(i, r, ty);
    }

    #[allow(clippy::too_many_arguments)]
    fn atomic_cas(&mut self, i: usize, r: ValueId, ty: Ty, ptr: ValueId, expected: ValueId, new: ValueId, success: AtomicOrder, failure: AtomicOrder) {
        // The stronger of the two orderings, as LLVM does for a `cas`.
        let acq = success.acquires() || failure.acquires();
        let rel = success.releases();
        let base = self.atomic_base(ptr);
        let e = self.use_g(expected, S0);
        if e != S0 {
            self.e(enc::mov_reg(Sz::X, S0, e));
        }
        let nv = self.use_g(new, S2);
        self.e(enc::cas(ty.bytes(), acq, rel, S0, nv, base));
        self.release_dying(i, &[ptr, expected, new]);
        self.atomic_result(i, r, ty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relocation_targets_are_checked() {
        let adrp = 0x9000_0008; // adrp x8, 0
        let ldr = 0xf940_0100; // ldr x0, [x8]
        let add = 0x9100_0100; // add x0, x8, #0
        let bl = 0x9400_0000;
        let str_sp = 0xf900_07e9; // str x9, [sp, #8]
        let ok = [
            (0, RelocKind::Page21, Sym::Global(0)),
            (4, RelocKind::PageOff12, Sym::Global(0)),
            (8, RelocKind::PageOff12, Sym::Data(0)),
            (12, RelocKind::Branch26, Sym::Func(0)),
        ];
        assert!(check_relocs(&[adrp, ldr, add, bl], &ok).is_ok());
        // An eviction store between ADRP and the load it pairs with (the M3A bug this
        // check was added for): the PageOff12 relocation lands on a store with an offset.
        let bad = [(0, RelocKind::Page21, Sym::Global(0)), (4, RelocKind::PageOff12, Sym::Global(0))];
        assert!(check_relocs(&[adrp, str_sp, ldr], &bad).is_err());
        assert!(check_relocs(&[ldr], &[(0, RelocKind::Page21, Sym::Global(0))]).is_err());
        assert!(check_relocs(&[adrp], &[(0, RelocKind::Branch26, Sym::Func(0))]).is_err());
        assert!(check_relocs(&[0x9100_0500], &[(0, RelocKind::PageOff12, Sym::Data(0))]).is_err(), "nonzero addend");
        assert!(check_relocs(&[], &[(0, RelocKind::Branch26, Sym::Func(0))]).is_err(), "out of range");
    }
}
