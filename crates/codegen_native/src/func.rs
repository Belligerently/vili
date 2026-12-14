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

use crate::enc::{self, Bfm, Cond, Csel, Fcvt, Fop2, Fsz, Idx, Logic, Ls, Mem, MovW, Op2, Rt, Shift, Sz, V, X};
use oir::{AbiParam, BinOp, CastOp, Ext, FloatCC, Func, InstKind, IntCC, Module, Sig, Term, Ty, UnOp, ValueId};

const S0: X = X::R(16);
const S1: X = X::R(17);
const S2: X = X::R(15);
const AT: X = X::R(8);
const F0: V = V(31);
const F1: V = V(30);
const FP: X = X::R(29);
const LR: X = X::R(30);

const G_CALLER: u32 = 0b111_1110_0000_0000; // x9..x14
const G_CALLEE: u32 = 0x1ff8_0000; // x19..x28
const F_CALLER: u32 = 0x1fff_0000; // v16..v28
const F_CALLEE: u32 = 0x0000_ff00; // v8..v15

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelocKind {
    Branch26,
    Page21,
    PageOff12,
}

pub struct FuncCode {
    pub words: Vec<u32>,
    /// (byte offset in the function, kind, target)
    pub relocs: Vec<(u32, RelocKind, Sym)>,
    /// Compact unwind encoding (frame-based).
    pub unwind: u32,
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
    }
}
fn mask(bits: u32) -> u64 {
    if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 }
}
fn sext_bits(v: u64, bits: u32) -> i64 {
    if bits >= 64 { v as i64 } else { ((v << (64 - bits)) as i64) >> (64 - bits) }
}

fn operands(k: &InstKind, mut f: impl FnMut(ValueId)) {
    match k {
        InstKind::LocalSet(_, v) | InstKind::GlobalSet(_, v) => f(*v),
        InstKind::Bin { a, b, .. } | InstKind::Icmp { a, b, .. } | InstKind::Fcmp { a, b, .. } => {
            f(*a);
            f(*b)
        }
        InstKind::Un { a, .. } | InstKind::Cast { a, .. } => f(*a),
        InstKind::Call { args, .. } | InstKind::CallExtern { args, .. } => args.iter().for_each(|v| f(*v)),
        InstKind::Iconst { .. } | InstKind::Fconst { .. } | InstKind::LocalGet(_) | InstKind::GlobalGet(_) | InstKind::DataAddr(_) => {}
    }
}
fn is_call(k: &InstKind) -> bool {
    matches!(k, InstKind::Call { .. } | InstKind::CallExtern { .. })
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
fn assign_args(params: &[AbiParam], arg_tys: &[Ty], fixed: usize) -> (Vec<ArgLoc>, u32) {
    let (mut ngrn, mut nsrn, mut stack) = (0u8, 0u8, 0u32);
    let mut out = Vec::with_capacity(arg_tys.len());
    for (k, &t) in arg_tys.iter().enumerate() {
        if k >= fixed {
            let off = align(stack, 8);
            out.push(ArgLoc::VarStack(off));
            stack = off + 8;
            continue;
        }
        let t = params.get(k).map(|p| p.ty).unwrap_or(t);
        if t.is_float() && nsrn < 8 {
            out.push(ArgLoc::F(nsrn));
            nsrn += 1;
        } else if !t.is_float() && ngrn < 8 {
            out.push(ArgLoc::G(ngrn));
            ngrn += 1;
        } else {
            let size = t.bits() / 8;
            let off = align(stack, size);
            out.push(ArgLoc::Stack(off));
            stack = off + size;
        }
    }
    (out, stack)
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

    // frame
    outgoing: u32,
    home: Vec<Loc>,
    slot_top: u32,
    slot_max: u32,
    free_slots: Vec<u32>,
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

    // per local scratch, generation-tagged
    gen_: u32,
    tag_a: Vec<(u32, u32)>,
    tag_b: Vec<(u32, u32)>,
    alias_until: Vec<(u32, u32)>,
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
            self.e(enc::ls_uimm(op, rt, X::Sp, off as i64));
        } else {
            self.e(enc::add_imm(Sz::X, AT, X::Sp, off >> 12, true));
            self.e(enc::ls_uimm(op, rt, AT, (off & 0xfff) as i64));
        }
    }

    fn mov_g(&mut self, t: Ty, rd: X, rs: X) {
        if rd != rs {
            self.e(enc::mov_reg(sz(t), rd, rs));
        }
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
                self.slot(true, Rt::V(s), off);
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
    fn alloc(&mut self, v: ValueId) -> Loc {
        if let Some(h) = self.hint[v.index()] {
            // x0–x7/v0–v7 are never in the pools; the hint's live range ends before any call.
            self.loc[v.index()] = h;
            self.owned[v.index()] = false;
            return h;
        }
        let float = self.ty(v).is_float();
        let cross = self.crosses[v.index()];
        let (free, caller, callee) = if float { (self.free_f, F_CALLER, F_CALLEE) } else { (self.free_g, G_CALLER, G_CALLEE) };
        let pick = |m: u32| if m == 0 { None } else { Some(m.trailing_zeros() as u8) };
        let r = if cross { pick(free & callee) } else { pick(free & caller).or_else(|| pick(free & callee)) };
        let loc = match r {
            Some(r) => {
                if float {
                    self.free_f &= !(1 << r);
                    if F_CALLEE & (1 << r) != 0 {
                        self.used_callee_f |= 1 << r;
                    }
                    Loc::F(r)
                } else {
                    self.free_g &= !(1 << r);
                    if G_CALLEE & (1 << r) != 0 {
                        self.used_callee_g |= 1 << r;
                    }
                    Loc::G(r)
                }
            }
            None => Loc::Slot(self.new_slot()),
        };
        self.loc[v.index()] = loc;
        self.owned[v.index()] = true;
        loc
    }
    fn release(&mut self, v: ValueId) {
        if !self.owned[v.index()] {
            return;
        }
        self.owned[v.index()] = false;
        match self.loc[v.index()] {
            Loc::G(r) => self.free_g |= 1 << r,
            Loc::F(r) => self.free_f |= 1 << r,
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
        self.alloc(v)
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
            if self.ty(v).is_float() {
                self.slot(false, Rt::V(F0), off);
            } else {
                self.slot(false, Rt::X(S0), off);
            }
        }
    }

    // ------------------------------------------------------------ per-block analysis

    fn prepass(&mut self, bi: usize) -> Option<usize> {
        let blk = &self.f.blocks[bi];
        let n = blk.insts.len();
        self.gen_ += 1;
        let gen_ = self.gen_;
        let mut calls = Vec::new();
        for (i, inst) in blk.insts.iter().enumerate() {
            let i = i as u32;
            operands(&inst.kind, |v| {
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
            if is_call(&inst.kind) {
                calls.push(i);
            }
        }
        match &blk.term {
            Term::Br { cond: v, .. } | Term::Ret(Some(v)) => {
                self.uses[v.index()] += 1;
                self.last_use[v.index()] = n as u32;
            }
            _ => {}
        }
        // A value crosses a call if a call lies strictly between its definition and last use.
        for inst in &blk.insts {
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
        for (c, inst) in blk.insts.iter().enumerate() {
            let (sig, args, fixed) = match &inst.kind {
                InstKind::Call { func, args } => (&self.m.funcs[func.index()].sig, args, args.len()),
                InstKind::CallExtern { ext, args, fixed } => {
                    let x = &self.m.externs[ext.index()];
                    (&x.sig, args, if x.variadic { *fixed } else { args.len() })
                }
                _ => continue,
            };
            let tys: Vec<Ty> = args.iter().map(|a| self.f.value_types[a.index()]).collect();
            let (locs, _) = assign_args(&sig.params, &tys, fixed);
            for (&a, al) in args.iter().zip(&locs) {
                if self.uses[a.index()] != 1 || self.crosses[a.index()] {
                    continue;
                }
                let d = self.def_pos[a.index()];
                let k = calls.partition_point(|&x| x <= d);
                if k < calls.len() && (calls[k] as usize) < c {
                    continue;
                }
                self.hint[a.index()] = match *al {
                    ArgLoc::G(n) => Some(Loc::G(n)),
                    ArgLoc::F(n) => Some(Loc::F(n)),
                    _ => None,
                };
            }
        }
        if let Term::Ret(Some(v)) = blk.term
            && self.uses[v.index()] == 1
            && calls.last().is_none_or(|&c| c <= self.def_pos[v.index()])
        {
            self.hint[v.index()] = Some(if self.ty(v).is_float() { Loc::F(0) } else { Loc::G(0) });
        }
        // Coalescing candidates (forward scan): a value used only by `LocalSet(l, v)` with no
        // read or write of `l` between its definition and that set.
        for (q, inst) in blk.insts.iter().enumerate() {
            match inst.kind {
                InstKind::LocalGet(l) => self.tag_a[l.index()] = (gen_, q as u32),
                InstKind::LocalSet(l, w) => {
                    let d = self.def_pos[w.index()];
                    let def_kind = &blk.insts[d as usize].kind;
                    let before = |t: (u32, u32)| t.0 != gen_ || t.1 < d;
                    if self.uses[w.index()] == 1
                        && !matches!(def_kind, InstKind::Iconst { .. } | InstKind::Fconst { .. })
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
        for (i, inst) in blk.insts.iter().enumerate().rev() {
            match inst.kind {
                InstKind::LocalSet(l, _) => self.tag_a[l.index()] = (gen_ | 0x8000_0000, i as u32),
                InstKind::LocalGet(l) => {
                    let v = inst.result.expect("verified");
                    let t = self.tag_a[l.index()];
                    let next_set = if t.0 == gen_ | 0x8000_0000 { t.1 } else { u32::MAX };
                    self.alias_ok[v.index()] = next_set >= self.last_use[v.index()];
                }
                _ => {}
            }
        }
        // Compare-and-branch fusion.
        if let Term::Br { cond, .. } = blk.term {
            let k = self.def_pos[cond.index()] as usize;
            if k < n
                && blk.insts[k].result == Some(cond)
                && matches!(blk.insts[k].kind, InstKind::Icmp { .. } | InstKind::Fcmp { .. })
                && self.uses[cond.index()] == 1
                && blk.insts[k + 1..].iter().all(|x| matches!(x.kind, InstKind::LocalGet(_) | InstKind::LocalSet(..)))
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
        if src != rd {
            self.e(enc::fmov_reg(fsz(t), rd, src));
        }
    }

    fn call(&mut self, i: usize, sig: &Sig, args: &[ValueId], fixed: usize, sym: Sym, result: Option<ValueId>) {
        let tys: Vec<Ty> = args.iter().map(|&a| self.ty(a)).collect();
        let (locs, _) = assign_args(&sig.params, &tys, fixed);
        for (k, (&a, &al)) in args.iter().zip(&locs).enumerate() {
            let t = tys[k];
            let ext = sig.params.get(k).map(|p| p.ext).unwrap_or(Ext::None);
            match al {
                ArgLoc::G(n) => self.place_g(a, X::R(n), ext),
                ArgLoc::F(n) => self.place_f(a, V(n)),
                ArgLoc::Stack(off) => {
                    if t.is_float() {
                        let s = self.use_f(a, F0);
                        self.e(enc::ls_uimm(Ls::Str(mem_of(t)), Rt::V(s), X::Sp, off as i64));
                    } else {
                        let s = self.use_g(a, S0);
                        self.e(enc::ls_uimm(Ls::Str(mem_of(t)), Rt::X(s), X::Sp, off as i64));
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
                        self.e(enc::ls_uimm(Ls::Str(Mem::D), Rt::V(s), X::Sp, off as i64));
                    } else {
                        let s = self.use_g(a, S0);
                        let s = if t.bits() < 64 && s != X::Zr {
                            self.e(enc::sxt(Sz::X, S0, s, t.bits()));
                            S0
                        } else {
                            s
                        };
                        self.e(enc::ls_uimm(Ls::Str(Mem::X), Rt::X(s), X::Sp, off as i64));
                    }
                }
            }
        }
        self.release_dying(i, args);
        self.reloc(RelocKind::Branch26, sym);
        self.e(enc::bl(0));
        if let Some(r) = result {
            if self.ty(r).is_float() {
                let rd = self.dst_f(i, r);
                self.e(enc::fmov_reg(fsz(self.ty(r)), rd, V(0)));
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
                if src != V(r) {
                    self.e(enc::fmov_reg(Fsz::D, V(r), src));
                }
            }
            Loc::Slot(off) => {
                if t.is_float() {
                    let s = self.use_f(v, F0);
                    self.slot(false, Rt::V(s), off);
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
        if t.is_float() {
            let rd = self.dst_f(i, r);
            match h {
                Loc::F(hr) => {
                    if V(hr) != rd {
                        self.e(enc::fmov_reg(Fsz::D, rd, V(hr)));
                    }
                }
                Loc::Slot(off) => self.slot(true, Rt::V(rd), off),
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
                    | InstKind::Un { .. }
                    | InstKind::Icmp { .. }
                    | InstKind::Fcmp { .. }
                    | InstKind::Cast { .. }
            ) || matches!(kind, InstKind::Bin { op, .. } if !matches!(op, BinOp::SDiv | BinOp::UDiv | BinOp::SRem | BinOp::URem));
            if pure && self.uses[r.index()] == 0 {
                let mut ops = Vec::new();
                operands(kind, |v| ops.push(v));
                self.release_dying(i, &ops);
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
                self.reloc(RelocKind::Page21, Sym::Global(g.0));
                self.e(enc::adrp(AT, 0));
                self.reloc(RelocKind::PageOff12, Sym::Global(g.0));
                if t.is_float() {
                    let rd = self.dst_f(i, r);
                    self.e(enc::ls_uimm(Ls::Ldr(mem_of(t)), Rt::V(rd), AT, 0));
                } else {
                    let rd = self.dst_g(i, r);
                    self.e(enc::ls_uimm(Ls::Ldr(mem_of(t)), Rt::X(rd), AT, 0));
                }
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
                if *op == UnOp::FNeg {
                    let ra = self.use_f(*a, F0);
                    self.release_dying(i, &[*a]);
                    let rd = self.dst_f(i, r);
                    self.e(enc::fneg(fsz(*ty), rd, ra));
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
                self.call(i, sig, args, args.len(), Sym::Func(func.0), result);
            }
            InstKind::CallExtern { ext, args, fixed } => {
                let x = &self.m.externs[ext.index()];
                let fixed = if x.variadic { *fixed } else { args.len() };
                self.call(i, &x.sig, args, fixed, Sym::Extern(ext.0), result);
            }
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

/// Compile one function.
pub fn compile(m: &Module, f: &Func, mode: Mode) -> Result<FuncCode, String> {
    let nv = f.value_types.len();
    let nl = f.locals.len();
    let nparams = f.sig.params.len();
    let mut cg = Cg {
        m,
        f,
        mode,
        code: Vec::with_capacity(f.blocks.iter().map(|b| b.insts.len()).sum::<usize>() * 2 + 16),
        err: None,
        relocs: Vec::new(),
        fixups: Vec::new(),
        block_pos: vec![0; f.blocks.len()],
        trap_used: false,
        outgoing: 0,
        home: vec![Loc::Unset; nl],
        slot_top: 0,
        slot_max: 0,
        free_slots: Vec::new(),
        used_callee_g: 0,
        used_callee_f: 0,
        pool_g: 0,
        pool_f: 0,
        free_g: 0,
        free_f: 0,
        loc: vec![Loc::Unset; nv],
        owned: vec![false; nv],
        uses: vec![0; nv],
        last_use: vec![0; nv],
        def_pos: vec![0; nv],
        crosses: vec![false; nv],
        alias_ok: vec![false; nv],
        coalesce: vec![None; nv],
        hint: vec![None; nv],
        gen_: 0,
        tag_a: vec![(0, 0); nl],
        tag_b: vec![(0, 0); nl],
        alias_until: vec![(0, 0); nl],
    };

    // ---- function-wide pre-pass: calls, outgoing area, local weights.
    let mut has_calls = false;
    let mut outgoing = 0u32;
    let mut depth = vec![0u32; f.blocks.len()];
    for (bi, blk) in f.blocks.iter().enumerate() {
        let targets: &[oir::BlockId] = match &blk.term {
            Term::Jump(t) => std::slice::from_ref(t),
            Term::Br { then_, else_, .. } => &[*then_, *else_][..],
            _ => &[],
        };
        // Back edge t <= bi: every block in [t, bi] is inside a loop.
        let mut spans = Vec::new();
        for t in targets {
            if t.index() <= bi {
                spans.push(t.index());
            }
        }
        for t in spans {
            for d in &mut depth[t..=bi] {
                *d += 1;
            }
        }
        for inst in &blk.insts {
            let (sig, args, fixed) = match &inst.kind {
                InstKind::Call { func, args } => (&m.funcs[func.index()].sig, args, args.len()),
                InstKind::CallExtern { ext, args, fixed } => {
                    let x = &m.externs[ext.index()];
                    (&x.sig, args, if x.variadic { *fixed } else { args.len() })
                }
                _ => continue,
            };
            has_calls = true;
            let tys: Vec<Ty> = args.iter().map(|a| f.value_types[a.index()]).collect();
            let (_, stack) = assign_args(&sig.params, &tys, fixed);
            outgoing = outgoing.max(stack);
        }
    }
    cg.outgoing = align(outgoing, 16);
    cg.slot_top = cg.outgoing;

    let mut weight = vec![0u64; nl];
    for w in &mut weight[..nparams] {
        *w += 1;
    }
    for (bi, blk) in f.blocks.iter().enumerate() {
        let w = 8u64.pow(depth[bi].min(5));
        for inst in &blk.insts {
            if let InstKind::LocalGet(l) | InstKind::LocalSet(l, _) = inst.kind {
                weight[l.index()] += w;
            }
        }
    }

    // ---- local homes.
    let (mut avail_g, mut avail_f, cap_g, cap_f) = match (mode, has_calls) {
        (Mode::Baseline, _) => (0, 0, 0, 0),
        (Mode::Fast, true) => (G_CALLEE, F_CALLEE, 8, 6),
        // Leaf: caller-saved registers first (no save cost); keep some for values.
        (Mode::Fast, false) => (G_CALLER & 0x0e00 | G_CALLEE, F_CALLER & 0x01ff_0000, 10, 9),
    };
    let mut order: Vec<usize> = (0..nl).filter(|&l| weight[l] >= 2).collect();
    order.sort_by(|&a, &b| weight[b].cmp(&weight[a]).then(a.cmp(&b)));
    let (mut ng, mut nf) = (0, 0);
    for l in order {
        let t = f.locals[l];
        let take = |avail: &mut u32| {
            let r = avail.trailing_zeros() as u8;
            *avail &= !(1 << r);
            r
        };
        if t.is_float() && nf < cap_f && avail_f != 0 {
            let r = take(&mut avail_f);
            cg.home[l] = Loc::F(r);
            if F_CALLEE & (1 << r) != 0 {
                cg.used_callee_f |= 1 << r;
            }
            nf += 1;
        } else if !t.is_float() && ng < cap_g && avail_g != 0 {
            let r = take(&mut avail_g);
            cg.home[l] = Loc::G(r);
            if G_CALLEE & (1 << r) != 0 {
                cg.used_callee_g |= 1 << r;
            }
            ng += 1;
        }
    }
    for l in 0..nl {
        // Locals that are never accessed (e.g. an unused context parameter) get no home.
        if cg.home[l] == Loc::Unset && weight[l] > (l < nparams) as u64 {
            cg.home[l] = Loc::Slot(cg.slot_top);
            cg.slot_top += 8;
        }
    }
    cg.slot_max = cg.slot_top;
    let homes_end = cg.slot_top;
    let homes_g: u32 = cg.home.iter().filter_map(|h| if let Loc::G(r) = h { Some(1u32 << r) } else { None }).fold(0, |a, b| a | b);
    let homes_f: u32 = cg.home.iter().filter_map(|h| if let Loc::F(r) = h { Some(1u32 << r) } else { None }).fold(0, |a, b| a | b);
    if mode == Mode::Fast {
        cg.pool_g = (G_CALLER | G_CALLEE) & !homes_g;
        cg.pool_f = (F_CALLER | F_CALLEE) & !homes_f;
    }

    // ---- entry: parameters to their homes, zero-initialise locals that may be read first.
    let ptys: Vec<Ty> = f.sig.params.iter().map(|p| p.ty).collect();
    let (plocs, _) = assign_args(&f.sig.params, &ptys, ptys.len());
    let mut read_first = vec![false; nl];
    {
        let mut written = vec![false; nl];
        for inst in &f.blocks[0].insts {
            match inst.kind {
                InstKind::LocalGet(l) if !written[l.index()] => read_first[l.index()] = true,
                InstKind::LocalSet(l, _) => written[l.index()] = true,
                _ => {}
            }
        }
        // Reads in other blocks of locals never written in the entry block.
        for blk in &f.blocks[1..] {
            for inst in &blk.insts {
                if let InstKind::LocalGet(l) = inst.kind
                    && !written[l.index()]
                {
                    read_first[l.index()] = true;
                }
            }
        }
    }
    for (k, pl) in plocs.iter().enumerate() {
        if weight[k] <= 1 {
            continue; // parameter never used
        }
        let t = ptys[k];
        let h = cg.home[k];
        match (*pl, h) {
            (ArgLoc::G(n), Loc::G(r)) => cg.e(enc::mov_reg(Sz::X, X::R(r), X::R(n))),
            (ArgLoc::G(n), Loc::Slot(off)) => cg.slot(false, Rt::X(X::R(n)), off),
            (ArgLoc::F(n), Loc::F(r)) => cg.e(enc::fmov_reg(Fsz::D, V(r), V(n))),
            (ArgLoc::F(n), Loc::Slot(off)) => cg.slot(false, Rt::V(V(n)), off),
            (ArgLoc::Stack(off), h) => {
                let o = 16 + off as i64;
                if t.is_float() {
                    let rt = if let Loc::F(r) = h { V(r) } else { F0 };
                    cg.e(enc::ls_uimm(Ls::Ldr(mem_of(t)), Rt::V(rt), FP, o));
                    if let Loc::Slot(s) = h {
                        cg.slot(false, Rt::V(F0), s);
                    }
                } else {
                    let rt = if let Loc::G(r) = h { X::R(r) } else { S0 };
                    cg.e(enc::ls_uimm(Ls::Ldr(mem_of(t)), Rt::X(rt), FP, o));
                    if let Loc::Slot(s) = h {
                        cg.slot(false, Rt::X(S0), s);
                    }
                }
            }
            _ => cg.bug("parameter home mismatch"),
        }
    }
    for l in nparams..nl {
        if !read_first[l] {
            continue;
        }
        match cg.home[l] {
            Loc::G(r) => cg.e(enc::movw(MovW::Movz, Sz::X, X::R(r), 0, 0)),
            Loc::F(r) => cg.e(enc::fmov_from_gp(Fsz::D, V(r), X::Zr)),
            Loc::Slot(off) => cg.slot(false, Rt::X(X::Zr), off),
            _ => {}
        }
    }

    // ---- blocks.
    let nb = f.blocks.len() as u32;
    for (bi, blk) in f.blocks.iter().enumerate() {
        cg.block_pos[bi] = cg.code.len() as u32;
        cg.free_g = cg.pool_g;
        cg.free_f = cg.pool_f;
        // Spill slots are block-local (values never cross blocks): reuse them per block.
        cg.free_slots.clear();
        cg.slot_top = homes_end;
        let fused = cg.prepass(bi);
        let mut pending: Option<Cond> = None;
        for (i, inst) in blk.insts.iter().enumerate() {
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
        let next = bi as u32 + 1;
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
                    if p.ty.is_float() {
                        cg.place_f(*v, V(0));
                    } else {
                        cg.place_g(*v, X::R(0), p.ext);
                    }
                }
                if next != nb {
                    cg.branch(Label::Epilogue, BrKind::B);
                }
            }
            Term::Unreachable => cg.e(enc::brk(1)),
        }
    }
    if let Some(e) = cg.err {
        return Err(e);
    }

    // ---- frame: callee-saved pairs below the frame record.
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
    if frame >= 1 << 24 {
        return Err(format!("{}: stack frame of {frame} bytes exceeds the native backend's limit (16 MiB)", f.name));
    }
    let mut pro = Vec::with_capacity(4 + pairs.len());
    let mut err = None;
    let mut p = |r: Result<u32, enc::EncError>| match r {
        Ok(w) => pro.push(w),
        Err(e) => err = Some(e.to_string()),
    };
    p(enc::pair(false, Idx::Pre, Rt::X(FP), Rt::X(LR), X::Sp, -16));
    p(enc::mov_sp(FP, X::Sp));
    if frame >> 12 != 0 {
        p(enc::sub_imm(Sz::X, X::Sp, X::Sp, frame >> 12, true));
    }
    if frame & 0xfff != 0 {
        p(enc::sub_imm(Sz::X, X::Sp, X::Sp, frame & 0xfff, false));
    }
    for (k, (a, b)) in pairs.iter().enumerate() {
        p(enc::pair(false, Idx::Offset, *a, *b, FP, -16 * (k as i64 + 1)));
    }
    let mut epi = Vec::with_capacity(4 + pairs.len());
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
    let mut words = pro;
    words.extend_from_slice(&cg.code);
    let epi_pos = words.len();
    words.extend_from_slice(&epi);
    let trap_pos = words.len();
    if cg.trap_used {
        words.push(enc::brk(1).expect("valid"));
    }
    for (at, label, kind) in cg.fixups {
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
        words[from] = w.map_err(|e| format!("{}: {e} (function too large for a single-pass branch layout)", f.name))?;
    }
    debug_assert_eq!(epi_pos, base + body_len);
    let relocs = cg.relocs.into_iter().map(|(off, k, s)| (off + 4 * base as u32, k, s)).collect();
    Ok(FuncCode { words, relocs, unwind })
}
