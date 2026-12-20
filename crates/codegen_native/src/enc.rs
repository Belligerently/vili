//! AArch64 (A64) instruction encoder: original implementation written from the Arm
//! Architecture Reference Manual's encoding tables (no code from other assemblers).
//!
//! Every function returns the 32-bit instruction word or an [`EncError`]; operands are
//! typed and validated (register class, SP/ZR legality per field, immediate ranges,
//! alignment of scaled offsets, shift amounts), so an invalid combination can never be
//! encoded silently. Validated against llvm-mc and the clang assembler by
//! `difftest enc` (byte-for-byte), plus the unit tests below.

use std::fmt;

/// General-purpose register operand. Field 31 means SP or ZR depending on the
/// instruction field; each encoder states which it accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum X {
    /// x0..x30 (w0..w30).
    R(u8),
    Zr,
    Sp,
}

/// SIMD&FP register v0..v31 (used as s or d).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct V(pub u8);

/// Integer operation width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sz {
    W,
    X,
}

/// Floating-point operation width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fsz {
    S,
    D,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cond {
    Eq = 0,
    Ne = 1,
    Hs = 2,
    Lo = 3,
    Mi = 4,
    Pl = 5,
    Vs = 6,
    Vc = 7,
    Hi = 8,
    Ls = 9,
    Ge = 10,
    Lt = 11,
    Gt = 12,
    Le = 13,
    Al = 14,
}

pub const CONDS: [Cond; 15] =
    [Cond::Eq, Cond::Ne, Cond::Hs, Cond::Lo, Cond::Mi, Cond::Pl, Cond::Vs, Cond::Vc, Cond::Hi, Cond::Ls, Cond::Ge, Cond::Lt, Cond::Gt, Cond::Le, Cond::Al];

impl Cond {
    pub fn invert(self) -> Cond {
        CONDS[(self as usize) ^ 1]
    }
    pub fn name(self) -> &'static str {
        ["eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le", "al"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    Lsl = 0,
    Lsr = 1,
    Asr = 2,
    Ror = 3,
}

/// Access size of a load/store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mem {
    B,
    H,
    W,
    X,
    S,
    D,
    /// A 128-bit SIMD&FP register (M7.5).
    Q,
}

impl Mem {
    pub fn bytes(self) -> i64 {
        match self {
            Mem::B => 1,
            Mem::H => 2,
            Mem::W | Mem::S => 4,
            Mem::X | Mem::D => 8,
            Mem::Q => 16,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncError(pub String);

impl fmt::Display for EncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "aarch64 encoding error: {}", self.0)
    }
}

pub type R = Result<u32, EncError>;

fn bad<T>(msg: impl Into<String>) -> Result<T, EncError> {
    Err(EncError(msg.into()))
}

fn sf(sz: Sz) -> u32 {
    match sz {
        Sz::W => 0,
        Sz::X => 1 << 31,
    }
}
fn bits(sz: Sz) -> u32 {
    match sz {
        Sz::W => 32,
        Sz::X => 64,
    }
}
fn ft(f: Fsz) -> u32 {
    match f {
        Fsz::S => 0,
        Fsz::D => 1 << 22,
    }
}

/// Register field where 31 encodes ZR.
fn zr(x: X) -> R {
    match x {
        X::R(n) if n <= 30 => Ok(n as u32),
        X::R(n) => bad(format!("x{n} is not a register")),
        X::Zr => Ok(31),
        X::Sp => bad("sp is not allowed in this operand (31 encodes zr here)"),
    }
}
/// Register field where 31 encodes SP.
fn sp(x: X) -> R {
    match x {
        X::R(n) if n <= 30 => Ok(n as u32),
        X::R(n) => bad(format!("x{n} is not a register")),
        X::Sp => Ok(31),
        X::Zr => bad("zr is not allowed in this operand (31 encodes sp here)"),
    }
}
fn vr(v: V) -> R {
    if v.0 <= 31 { Ok(v.0 as u32) } else { bad(format!("v{} is not a register", v.0)) }
}

fn uimm(v: u64, width: u32, what: &str) -> R {
    if v < (1u64 << width) { Ok(v as u32) } else { bad(format!("{what} {v} out of range 0..{}", (1u64 << width) - 1)) }
}

/// Scaled signed immediate (branch displacement, pair offset): `v` must be a multiple of
/// `scale` and fit in `width` bits after scaling.
fn simm_scaled(v: i64, scale: i64, width: u32, what: &str) -> R {
    if v % scale != 0 {
        return bad(format!("{what} {v} is not a multiple of {scale}"));
    }
    let s = v / scale;
    let lim = 1i64 << (width - 1);
    if s < -lim || s >= lim {
        return bad(format!("{what} {v} out of range {}..{}", -lim * scale, (lim - 1) * scale));
    }
    Ok((s as u32) & ((1u32 << width) - 1))
}

// ---------------------------------------------------------------- integer arithmetic

fn addsub_imm(base: u32, sz: Sz, rd: u32, rn: X, imm: u32, lsl12: bool) -> R {
    let imm = uimm(imm as u64, 12, "add/sub immediate")?;
    Ok(base | sf(sz) | (lsl12 as u32) << 22 | imm << 10 | sp(rn)? << 5 | rd)
}
/// `add rd, rn, #imm{, lsl #12}` (rd and rn may be SP).
pub fn add_imm(sz: Sz, rd: X, rn: X, imm: u32, lsl12: bool) -> R {
    addsub_imm(0x1100_0000, sz, sp(rd)?, rn, imm, lsl12)
}
pub fn sub_imm(sz: Sz, rd: X, rn: X, imm: u32, lsl12: bool) -> R {
    addsub_imm(0x5100_0000, sz, sp(rd)?, rn, imm, lsl12)
}
/// `adds rd, rn, #imm` (rd may be ZR: `cmn`).
pub fn adds_imm(sz: Sz, rd: X, rn: X, imm: u32, lsl12: bool) -> R {
    addsub_imm(0x3100_0000, sz, zr(rd)?, rn, imm, lsl12)
}
/// `subs rd, rn, #imm` (rd may be ZR: `cmp`).
pub fn subs_imm(sz: Sz, rd: X, rn: X, imm: u32, lsl12: bool) -> R {
    addsub_imm(0x7100_0000, sz, zr(rd)?, rn, imm, lsl12)
}
pub fn cmp_imm(sz: Sz, rn: X, imm: u32) -> R {
    subs_imm(sz, X::Zr, rn, imm, false)
}

/// Shifted-register form; `ror` is valid only for the logical instructions.
fn shifted(base: u32, sz: Sz, rd: X, rn: X, rm: X, sh: Shift, amt: u32) -> R {
    let logical = base & 0x1f00_0000 == 0x0a00_0000;
    if sh == Shift::Ror && !logical {
        return bad("ror is not a valid shift for add/sub");
    }
    if amt >= bits(sz) {
        return bad(format!("shift amount {amt} out of range for {}-bit operation", bits(sz)));
    }
    Ok(base | sf(sz) | (sh as u32) << 22 | zr(rm)? << 16 | amt << 10 | zr(rn)? << 5 | zr(rd)?)
}
/// `add rd, rn, rm{, shift #amt}` (shifted register form: no SP operands).
pub fn add_reg(sz: Sz, rd: X, rn: X, rm: X, sh: Shift, amt: u32) -> R {
    shifted(0x0b00_0000, sz, rd, rn, rm, sh, amt)
}
pub fn sub_reg(sz: Sz, rd: X, rn: X, rm: X, sh: Shift, amt: u32) -> R {
    shifted(0x4b00_0000, sz, rd, rn, rm, sh, amt)
}
pub fn adds_reg(sz: Sz, rd: X, rn: X, rm: X, sh: Shift, amt: u32) -> R {
    shifted(0x2b00_0000, sz, rd, rn, rm, sh, amt)
}
pub fn subs_reg(sz: Sz, rd: X, rn: X, rm: X, sh: Shift, amt: u32) -> R {
    shifted(0x6b00_0000, sz, rd, rn, rm, sh, amt)
}
pub fn cmp_reg(sz: Sz, rn: X, rm: X) -> R {
    subs_reg(sz, X::Zr, rn, rm, Shift::Lsl, 0)
}
pub fn neg(sz: Sz, rd: X, rm: X) -> R {
    sub_reg(sz, rd, X::Zr, rm, Shift::Lsl, 0)
}
/// Data-processing (1 source): `clz`, `rbit`, `rev`, `rev16` (M4).
fn dp1(base: u32, sz: Sz, rd: X, rn: X) -> R {
    Ok(base | sf(sz) | zr(rn)? << 5 | zr(rd)?)
}
pub fn clz(sz: Sz, rd: X, rn: X) -> R {
    dp1(0x5ac0_1000, sz, rd, rn)
}
pub fn rbit(sz: Sz, rd: X, rn: X) -> R {
    dp1(0x5ac0_0000, sz, rd, rn)
}
/// Reverse the bytes of the whole register.
pub fn rev(sz: Sz, rd: X, rn: X) -> R {
    dp1(if sz == Sz::X { 0x5ac0_0c00 } else { 0x5ac0_0800 }, sz, rd, rn)
}
/// Reverse the bytes of each halfword.
pub fn rev16(sz: Sz, rd: X, rn: X) -> R {
    dp1(0x5ac0_0400, sz, rd, rn)
}

/// Logical (shifted register) operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Logic {
    And,
    Bic,
    Orr,
    Orn,
    Eor,
    Eon,
    Ands,
    Bics,
}
pub fn logic_reg(op: Logic, sz: Sz, rd: X, rn: X, rm: X, sh: Shift, amt: u32) -> R {
    let base = match op {
        Logic::And => 0x0a00_0000,
        Logic::Bic => 0x0a20_0000,
        Logic::Orr => 0x2a00_0000,
        Logic::Orn => 0x2a20_0000,
        Logic::Eor => 0x4a00_0000,
        Logic::Eon => 0x4a20_0000,
        Logic::Ands => 0x6a00_0000,
        Logic::Bics => 0x6a20_0000,
    };
    shifted(base, sz, rd, rn, rm, sh, amt)
}
/// `mov rd, rm` between general registers (not SP): `orr rd, zr, rm`.
pub fn mov_reg(sz: Sz, rd: X, rm: X) -> R {
    logic_reg(Logic::Orr, sz, rd, X::Zr, rm, Shift::Lsl, 0)
}
/// `mov` to or from SP: `add rd, rn, #0`.
pub fn mov_sp(rd: X, rn: X) -> R {
    add_imm(Sz::X, rd, rn, 0, false)
}

/// Encode `value` as an A64 bitmask immediate for a `sz`-bit operation: (N, immr, imms).
/// Returns `None` if it is not representable (all zeros, all ones, or not a rotated run of
/// ones replicated with a power-of-two period).
pub fn bitmask_imm(value: u64, sz: Sz) -> Option<(u32, u32, u32)> {
    let width = bits(sz);
    let value = if sz == Sz::W {
        if value >> 32 != 0 {
            return None;
        }
        value | value << 32 // a 32-bit pattern is checked as its 64-bit replication
    } else {
        value
    };
    if value == 0 || value == u64::MAX {
        return None;
    }
    // Smallest element size e whose replication reproduces the value.
    let mut e = 64u32;
    while e > 2 {
        let half = e / 2;
        let mask = (1u64 << half) - 1;
        if (value & mask) != ((value >> half) & mask) {
            break;
        }
        e = half;
    }
    if e > width {
        return None;
    }
    let emask = if e == 64 { u64::MAX } else { (1u64 << e) - 1 };
    let elem = value & emask;
    let ones = elem.count_ones();
    // elem must be ROR_e(Ones(ones), r) for some r.
    let run = if ones == 64 { u64::MAX } else { (1u64 << ones) - 1 };
    let ror = |x: u64, r: u32| if r == 0 { x } else { ((x >> r) | (x << (e - r))) & emask };
    let r = (0..e).find(|&r| ror(run, r) == elem)?;
    let n = (e == 64) as u32;
    let imms = ((!(e - 1) << 1) & 0x3f) | (ones - 1);
    Some((n, r, imms))
}

/// Logical immediate: `and`/`orr`/`eor` (rd may be SP) and `ands` (rd may be ZR).
pub fn logic_imm(op: Logic, sz: Sz, rd: X, rn: X, value: u64) -> R {
    let (base, rd) = match op {
        Logic::And => (0x1200_0000, sp(rd)?),
        Logic::Orr => (0x3200_0000, sp(rd)?),
        Logic::Eor => (0x5200_0000, sp(rd)?),
        Logic::Ands => (0x7200_0000, zr(rd)?),
        _ => return bad(format!("{op:?} has no immediate form")),
    };
    let Some((n, immr, imms)) = bitmask_imm(value, sz) else {
        return bad(format!("{value:#x} is not a valid {}-bit logical immediate", bits(sz)));
    };
    Ok(base | sf(sz) | n << 22 | immr << 16 | imms << 10 | zr(rn)? << 5 | rd)
}

/// Data-processing (2 source): division and variable shifts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op2 {
    Udiv,
    Sdiv,
    Lslv,
    Lsrv,
    Asrv,
    Rorv,
}
pub fn op2(op: Op2, sz: Sz, rd: X, rn: X, rm: X) -> R {
    let opc = match op {
        Op2::Udiv => 0b000010,
        Op2::Sdiv => 0b000011,
        Op2::Lslv => 0b001000,
        Op2::Lsrv => 0b001001,
        Op2::Asrv => 0b001010,
        Op2::Rorv => 0b001011,
    };
    Ok(0x1ac0_0000 | sf(sz) | zr(rm)? << 16 | opc << 10 | zr(rn)? << 5 | zr(rd)?)
}

/// `umulh xd, xn, xm`: the high 64 bits of the unsigned 128-bit product (M6).
pub fn umulh(rd: X, rn: X, rm: X) -> R {
    Ok(0x9bc0_7c00 | zr(rm)? << 16 | zr(rn)? << 5 | zr(rd)?)
}

/// `madd rd, rn, rm, ra` = ra + rn*rm; `msub` = ra - rn*rm.
pub fn madd(sz: Sz, rd: X, rn: X, rm: X, ra: X) -> R {
    Ok(0x1b00_0000 | sf(sz) | zr(rm)? << 16 | zr(ra)? << 10 | zr(rn)? << 5 | zr(rd)?)
}
pub fn msub(sz: Sz, rd: X, rn: X, rm: X, ra: X) -> R {
    Ok(0x1b00_8000 | sf(sz) | zr(rm)? << 16 | zr(ra)? << 10 | zr(rn)? << 5 | zr(rd)?)
}
pub fn mul(sz: Sz, rd: X, rn: X, rm: X) -> R {
    madd(sz, rd, rn, rm, X::Zr)
}

/// Bitfield move: `sbfm`, `bfm`, `ubfm` (N = sf).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bfm {
    Sbfm,
    Bfm,
    Ubfm,
}
pub fn bfm(op: Bfm, sz: Sz, rd: X, rn: X, immr: u32, imms: u32) -> R {
    let w = bits(sz);
    if immr >= w || imms >= w {
        return bad(format!("bitfield immr/imms {immr}/{imms} out of range for {w}-bit operation"));
    }
    let base = match op {
        Bfm::Sbfm => 0x1300_0000,
        Bfm::Bfm => 0x3300_0000,
        Bfm::Ubfm => 0x5300_0000,
    };
    let n = if sz == Sz::X { 1 << 22 } else { 0 };
    Ok(base | sf(sz) | n | immr << 16 | imms << 10 | zr(rn)? << 5 | zr(rd)?)
}
pub fn lsl_imm(sz: Sz, rd: X, rn: X, s: u32) -> R {
    let w = bits(sz);
    if s >= w {
        return bad(format!("lsl #{s} out of range"));
    }
    bfm(Bfm::Ubfm, sz, rd, rn, (w - s) % w, w - 1 - s)
}
pub fn lsr_imm(sz: Sz, rd: X, rn: X, s: u32) -> R {
    if s >= bits(sz) {
        return bad(format!("lsr #{s} out of range"));
    }
    bfm(Bfm::Ubfm, sz, rd, rn, s, bits(sz) - 1)
}
pub fn asr_imm(sz: Sz, rd: X, rn: X, s: u32) -> R {
    if s >= bits(sz) {
        return bad(format!("asr #{s} out of range"));
    }
    bfm(Bfm::Sbfm, sz, rd, rn, s, bits(sz) - 1)
}
/// Sign-extend the low `from` bits (8, 16 or 32) of rn into a `sz`-bit register.
pub fn sxt(sz: Sz, rd: X, rn: X, from: u32) -> R {
    if !matches!(from, 8 | 16 | 32) || from >= bits(sz) {
        return bad(format!("sxt from {from} bits into {} bits", bits(sz)));
    }
    bfm(Bfm::Sbfm, sz, rd, rn, 0, from - 1)
}
/// Zero-extend the low 8 or 16 bits (`uxtb`/`uxth`, a W operation clearing bits 63:32).
pub fn uxt(rd: X, rn: X, from: u32) -> R {
    if !matches!(from, 8 | 16) {
        return bad(format!("uxt from {from} bits (use mov w, w for 32)"));
    }
    bfm(Bfm::Ubfm, Sz::W, rd, rn, 0, from - 1)
}

/// Conditional select family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Csel {
    Csel,
    Csinc,
    Csinv,
    Csneg,
}
pub fn csel(op: Csel, sz: Sz, rd: X, rn: X, rm: X, c: Cond) -> R {
    let base = match op {
        Csel::Csel => 0x1a80_0000,
        Csel::Csinc => 0x1a80_0400,
        Csel::Csinv => 0x5a80_0000,
        Csel::Csneg => 0x5a80_0400,
    };
    Ok(base | sf(sz) | zr(rm)? << 16 | (c as u32) << 12 | zr(rn)? << 5 | zr(rd)?)
}
/// `cset rd, c` = `csinc rd, zr, zr, !c`.
pub fn cset(sz: Sz, rd: X, c: Cond) -> R {
    if matches!(c, Cond::Al) {
        return bad("cset with al");
    }
    csel(Csel::Csinc, sz, rd, X::Zr, X::Zr, c.invert())
}

/// Move wide: `movz`, `movn`, `movk` with `lsl #(16*hw)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovW {
    Movn,
    Movz,
    Movk,
}
pub fn movw(op: MovW, sz: Sz, rd: X, imm16: u32, hw: u32) -> R {
    let imm16 = uimm(imm16 as u64, 16, "move-wide immediate")?;
    let max_hw = if sz == Sz::X { 3 } else { 1 };
    if hw > max_hw {
        return bad(format!("move-wide shift {} out of range for {}-bit register", hw * 16, bits(sz)));
    }
    let base = match op {
        MovW::Movn => 0x1280_0000,
        MovW::Movz => 0x5280_0000,
        MovW::Movk => 0x7280_0000,
    };
    Ok(base | sf(sz) | hw << 21 | imm16 << 5 | zr(rd)?)
}

// ---------------------------------------------------------------- loads and stores

/// Load/store kinds. Signed loads name their destination width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ls {
    Str(Mem),
    Ldr(Mem),
    /// `ldrsb`/`ldrsh`/`ldrsw` into a W (only B, H) or X register.
    Ldrs(Mem, Sz),
}

fn ls_base(op: Ls) -> Result<u32, EncError> {
    // size | 111 | V | 00 | opc in the "unscaled" layout; the unsigned-offset form adds 1<<24.
    Ok(match op {
        Ls::Str(Mem::B) => 0x3800_0000,
        Ls::Ldr(Mem::B) => 0x3840_0000,
        Ls::Ldrs(Mem::B, Sz::X) => 0x3880_0000,
        Ls::Ldrs(Mem::B, Sz::W) => 0x38c0_0000,
        Ls::Str(Mem::H) => 0x7800_0000,
        Ls::Ldr(Mem::H) => 0x7840_0000,
        Ls::Ldrs(Mem::H, Sz::X) => 0x7880_0000,
        Ls::Ldrs(Mem::H, Sz::W) => 0x78c0_0000,
        Ls::Str(Mem::W) => 0xb800_0000,
        Ls::Ldr(Mem::W) => 0xb840_0000,
        Ls::Ldrs(Mem::W, Sz::X) => 0xb880_0000,
        Ls::Str(Mem::X) => 0xf800_0000,
        Ls::Ldr(Mem::X) => 0xf840_0000,
        Ls::Str(Mem::S) => 0xbc00_0000,
        Ls::Ldr(Mem::S) => 0xbc40_0000,
        Ls::Str(Mem::D) => 0xfc00_0000,
        Ls::Ldr(Mem::D) => 0xfc40_0000,
        Ls::Str(Mem::Q) => 0x3c80_0000,
        Ls::Ldr(Mem::Q) => 0x3cc0_0000,
        _ => return bad(format!("invalid load/store {op:?}")),
    })
}

fn ls_mem(op: Ls) -> Mem {
    match op {
        Ls::Str(m) | Ls::Ldr(m) | Ls::Ldrs(m, _) => m,
    }
}

/// The transfer register: a GPR (ZR allowed) for integer sizes, an FP register for S/D.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rt {
    X(X),
    V(V),
}
fn rt_field(op: Ls, rt: Rt) -> R {
    match (ls_mem(op), rt) {
        (Mem::S | Mem::D | Mem::Q, Rt::V(v)) => vr(v),
        (Mem::S | Mem::D | Mem::Q, Rt::X(_)) => bad("FP load/store needs an FP register"),
        (_, Rt::X(x)) => zr(x),
        (_, Rt::V(_)) => bad("integer load/store needs a general register"),
    }
}

/// `ldr/str rt, [rn, #off]` with an unsigned offset scaled by the access size.
pub fn ls_uimm(op: Ls, rt: Rt, rn: X, off: i64) -> R {
    let size = ls_mem(op).bytes();
    if off < 0 || off % size != 0 || off / size > 4095 {
        return bad(format!("unsigned offset {off} invalid for {size}-byte access (0..={} step {size})", 4095 * size));
    }
    Ok(ls_base(op)? | 1 << 24 | ((off / size) as u32) << 10 | sp(rn)? << 5 | rt_field(op, rt)?)
}

/// `ldur/stur rt, [rn, #off]` with an unscaled signed 9-bit offset.
pub fn ls_simm9(op: Ls, rt: Rt, rn: X, off: i64) -> R {
    if !(-256..=255).contains(&off) {
        return bad(format!("unscaled offset {off} out of range -256..=255"));
    }
    Ok(ls_base(op)? | ((off as u32) & 0x1ff) << 12 | sp(rn)? << 5 | rt_field(op, rt)?)
}

/// Pair addressing mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idx {
    Post,
    Pre,
    Offset,
}
/// `stp`/`ldp` of two X or two D registers, offset scaled by 8 (-512..=504).
pub fn pair(load: bool, idx: Idx, r1: Rt, r2: Rt, rn: X, off: i64) -> R {
    let (base, a, b, gp) = match (r1, r2) {
        (Rt::X(a), Rt::X(b)) => (0xa800_0000u32, zr(a)?, zr(b)?, true),
        (Rt::V(a), Rt::V(b)) => (0x6c00_0000u32, vr(a)?, vr(b)?, false),
        _ => return bad("pair registers must both be general or both FP"),
    };
    // CONSTRAINED UNPREDICTABLE forms (Arm ARM, LDP/STP): rejected as a policy. Some
    // assemblers accept them with a warning; the backend never needs them.
    if load && a == b {
        return bad("ldp with identical destination registers is unpredictable");
    }
    let mode = match idx {
        Idx::Post => 1 << 23,
        Idx::Pre => 3 << 23,
        Idx::Offset => 2 << 23,
    };
    let rn_f = sp(rn)?;
    if gp && idx != Idx::Offset && (rn_f == a || rn_f == b) && rn_f != 31 {
        return bad("writeback pair with base register among the transfer registers is unpredictable");
    }
    let imm7 = simm_scaled(off, 8, 7, "pair offset")?;
    Ok(base | mode | (load as u32) << 22 | imm7 << 15 | b << 10 | rn_f << 5 | a)
}

// ---------------------------------------------------------------- atomics (M7)

/// The `size` field of an atomic access: 0 byte, 1 halfword, 2 word, 3 doubleword.
fn atomic_size(bytes: u32) -> R {
    match bytes {
        1 => Ok(0),
        2 => Ok(1),
        4 => Ok(2),
        8 => Ok(3),
        _ => bad(format!("no {bytes}-byte atomic access")),
    }
}

/// `ldar{b,h} rt, [rn]` (load-acquire) of a `bytes`-wide value, zero-extended.
pub fn ldar(bytes: u32, rt: X, rn: X) -> R {
    Ok(atomic_size(bytes)? << 30 | 0x08df_fc00 | sp(rn)? << 5 | zr(rt)?)
}

/// `stlr{b,h} rt, [rn]` (store-release).
pub fn stlr(bytes: u32, rt: X, rn: X) -> R {
    Ok(atomic_size(bytes)? << 30 | 0x089f_fc00 | sp(rn)? << 5 | zr(rt)?)
}

/// An ARMv8.1 LSE atomic memory operation (`ldadd`, `ldclr`, `ldeor`, `ldset`, `swp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lse {
    /// `mem += rs`.
    Add,
    /// `mem &= ~rs`.
    Clr,
    /// `mem ^= rs`.
    Eor,
    /// `mem |= rs`.
    Set,
    /// `mem = rs`.
    Swp,
}

/// `ld<op>{a}{l}{b,h} rs, rt, [rn]` / `swp...`: atomically apply `op` with `rs` to the
/// `bytes`-wide value at `rn`; `rt` receives the previous value (zero-extended). `acq`/`rel`
/// add acquire/release semantics.
pub fn lse(op: Lse, bytes: u32, acq: bool, rel: bool, rs: X, rt: X, rn: X) -> R {
    let (o3, opc) = match op {
        Lse::Add => (0, 0),
        Lse::Clr => (0, 1),
        Lse::Eor => (0, 2),
        Lse::Set => (0, 3),
        Lse::Swp => (1, 0),
    };
    Ok(atomic_size(bytes)? << 30 | 0x3820_0000 | (acq as u32) << 23 | (rel as u32) << 22 | zr(rs)? << 16 | o3 << 15 | opc << 12 | sp(rn)? << 5 | zr(rt)?)
}

/// `cas{a}{l}{b,h} rs, rt, [rn]`: if the `bytes`-wide value at `rn` equals `rs`, store `rt`;
/// `rs` receives the value read (zero-extended) either way.
pub fn cas(bytes: u32, acq: bool, rel: bool, rs: X, rt: X, rn: X) -> R {
    Ok(atomic_size(bytes)? << 30 | 0x08a0_7c00 | (acq as u32) << 22 | zr(rs)? << 16 | (rel as u32) << 15 | sp(rn)? << 5 | zr(rt)?)
}

/// `dmb ish` (`loads_only`: `dmb ishld`), a data memory barrier for the inner shareable
/// domain.
pub fn dmb_ish(loads_only: bool) -> R {
    Ok(0xd503_30bf | if loads_only { 0b1001 } else { 0b1011 } << 8)
}

// ---------------------------------------------------------------- branches

/// `b` with a byte displacement (multiple of 4, ±128 MiB).
pub fn b(off: i64) -> R {
    Ok(0x1400_0000 | simm_scaled(off, 4, 26, "branch displacement")?)
}
pub fn bl(off: i64) -> R {
    Ok(0x9400_0000 | simm_scaled(off, 4, 26, "branch displacement")?)
}
/// `b.cond` (±1 MiB).
pub fn b_cond(c: Cond, off: i64) -> R {
    Ok(0x5400_0000 | simm_scaled(off, 4, 19, "conditional branch displacement")? << 5 | c as u32)
}
pub fn cbz(sz: Sz, rt: X, off: i64) -> R {
    Ok(0x3400_0000 | sf(sz) | simm_scaled(off, 4, 19, "cbz displacement")? << 5 | zr(rt)?)
}
pub fn cbnz(sz: Sz, rt: X, off: i64) -> R {
    Ok(0x3500_0000 | sf(sz) | simm_scaled(off, 4, 19, "cbnz displacement")? << 5 | zr(rt)?)
}
pub fn ret(rn: X) -> R {
    Ok(0xd65f_0000 | zr(rn)? << 5)
}
pub fn blr(rn: X) -> R {
    Ok(0xd63f_0000 | zr(rn)? << 5)
}
pub fn brk(imm: u32) -> R {
    Ok(0xd420_0000 | uimm(imm as u64, 16, "brk immediate")? << 5)
}
pub const NOP: u32 = 0xd503_201f;
/// `isb` (instruction synchronization barrier; upstream's arm64 `cpu_relax`).
pub const ISB: u32 = 0xd503_3fdf;

/// `mrs xd, CNTVCT_EL0` (M7: `intrinsics.read_cycle_counter`, as LLVM's arm64
/// `readcyclecounter`), or with `frequency` `mrs xd, CNTFRQ_EL0`
/// (`read_cycle_counter_frequency`).
pub fn mrs_counter(frequency: bool, rd: X) -> R {
    Ok(if frequency { oir::aarch64::MRS_CNTFRQ_EL0 } else { oir::aarch64::MRS_CNTVCT_EL0 } | zr(rd)?)
}

/// `adrp rd, page` with a page displacement (in 4 KiB pages, ±1 Mi pages).
pub fn adrp(rd: X, pages: i64) -> R {
    let lim = 1i64 << 20;
    if pages < -lim || pages >= lim {
        return bad(format!("adrp page displacement {pages} out of range"));
    }
    let v = (pages as u32) & 0x1f_ffff;
    Ok(0x9000_0000 | (v & 3) << 29 | (v >> 2) << 5 | zr(rd)?)
}

// ---------------------------------------------------------------- floating point

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fop2 {
    Fmul,
    Fdiv,
    Fadd,
    Fsub,
}
pub fn fop2(op: Fop2, f: Fsz, vd: V, vn: V, vm: V) -> R {
    let opc = match op {
        Fop2::Fmul => 0,
        Fop2::Fdiv => 1,
        Fop2::Fadd => 2,
        Fop2::Fsub => 3,
    };
    Ok(0x1e20_0800 | ft(f) | vr(vm)? << 16 | opc << 12 | vr(vn)? << 5 | vr(vd)?)
}
pub fn fmov_reg(f: Fsz, vd: V, vn: V) -> R {
    Ok(0x1e20_4000 | ft(f) | vr(vn)? << 5 | vr(vd)?)
}
pub fn fneg(f: Fsz, vd: V, vn: V) -> R {
    Ok(0x1e21_4000 | ft(f) | vr(vn)? << 5 | vr(vd)?)
}
pub fn fsqrt(f: Fsz, vd: V, vn: V) -> R {
    Ok(0x1e21_c000 | ft(f) | vr(vn)? << 5 | vr(vd)?)
}
/// `frintn`/`frintp`/`frintm`/`frintz` (`rmode` 0, 1, 2, 3): round to an integral value
/// (M7.5).
pub fn frint(rmode: u32, f: Fsz, vd: V, vn: V) -> R {
    Ok(0x1e24_4000 | rmode << 15 | ft(f) | vr(vn)? << 5 | vr(vd)?)
}
/// `fcvt` between single and double (`from` -> the other width).
pub fn fcvt(from: Fsz, vd: V, vn: V) -> R {
    let base = match from {
        Fsz::S => 0x1e22_c000, // fcvt dD, sN
        Fsz::D => 0x1e62_4000, // fcvt sD, dN
    };
    Ok(base | vr(vn)? << 5 | vr(vd)?)
}
pub fn fcmp(f: Fsz, vn: V, vm: V) -> R {
    Ok(0x1e20_2000 | ft(f) | vr(vm)? << 16 | vr(vn)? << 5)
}
pub fn fcmp_zero(f: Fsz, vn: V) -> R {
    Ok(0x1e20_2008 | ft(f) | vr(vn)? << 5)
}
pub fn fcsel(f: Fsz, vd: V, vn: V, vm: V, c: Cond) -> R {
    Ok(0x1e20_0c00 | ft(f) | vr(vm)? << 16 | (c as u32) << 12 | vr(vn)? << 5 | vr(vd)?)
}

/// Integer <-> float conversions and moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fcvt {
    /// signed int -> float
    Scvtf,
    /// unsigned int -> float
    Ucvtf,
    /// float -> signed int, round toward zero (saturating, NaN -> 0)
    Fcvtzs,
    /// float -> unsigned int, round toward zero (saturating, NaN -> 0)
    Fcvtzu,
}
pub fn int_to_float(op: Fcvt, f: Fsz, sz: Sz, vd: V, rn: X) -> R {
    let opc = match op {
        Fcvt::Scvtf => 0x1e22_0000,
        Fcvt::Ucvtf => 0x1e23_0000,
        _ => return bad(format!("{op:?} is not an int -> float conversion")),
    };
    Ok(opc | sf(sz) | ft(f) | zr(rn)? << 5 | vr(vd)?)
}
pub fn float_to_int(op: Fcvt, sz: Sz, f: Fsz, rd: X, vn: V) -> R {
    let opc = match op {
        Fcvt::Fcvtzs => 0x1e38_0000,
        Fcvt::Fcvtzu => 0x1e39_0000,
        _ => return bad(format!("{op:?} is not a float -> int conversion")),
    };
    Ok(opc | sf(sz) | ft(f) | vr(vn)? << 5 | zr(rd)?)
}
/// `fmov sD, wN` / `fmov dD, xN` (bit copy).
pub fn fmov_from_gp(f: Fsz, vd: V, rn: X) -> R {
    let s = if f == Fsz::D { 1 << 31 } else { 0 };
    Ok(0x1e27_0000 | s | ft(f) | zr(rn)? << 5 | vr(vd)?)
}
/// `fmov wD, sN` / `fmov xD, dN` (bit copy).
pub fn fmov_to_gp(f: Fsz, rd: X, vn: V) -> R {
    let s = if f == Fsz::D { 1 << 31 } else { 0 };
    Ok(0x1e26_0000 | s | ft(f) | vr(vn)? << 5 | zr(rd)?)
}

/// The 8-bit FP immediate encoding of `value`, if it is ±(16..=31)/16 × 2^(-3..=4).
pub fn fp_imm8(value: f64) -> Option<u32> {
    if !value.is_finite() || value == 0.0 {
        return None;
    }
    let bits = value.to_bits();
    let sign = (bits >> 63) as u32;
    let exp = ((bits >> 52) & 0x7ff) as i32 - 1023;
    let frac = bits & 0xf_ffff_ffff_ffff;
    if !(-3..=4).contains(&exp) || frac & ((1u64 << 48) - 1) != 0 {
        return None;
    }
    let mant = (frac >> 48) as u32; // 4 bits
    // imm8 = a:b:cd:efgh, exponent = NOT(b):c:d (3 bits) relative to bias 3.
    let e3 = (exp + 3) as u32; // 0..=7
    let b = ((e3 >> 2) & 1) ^ 1;
    let cd = e3 & 3;
    Some(sign << 7 | b << 6 | cd << 4 | mant)
}
pub fn fmov_imm(f: Fsz, vd: V, value: f64) -> R {
    if f == Fsz::S && (value as f32) as f64 != value {
        return bad(format!("{value} is not an f32 value"));
    }
    let Some(imm8) = fp_imm8(value) else {
        return bad(format!("{value} is not encodable as an 8-bit FP immediate"));
    };
    Ok(0x1e20_1000 | ft(f) | imm8 << 13 | vr(vd)?)
}

// ---------------------------------------------------------------- vectors (M7.5)

/// The lane size of a 128-bit vector instruction: `.16b`, `.8h`, `.4s`, `.2d`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vsz {
    B,
    H,
    S,
    D,
}

impl Vsz {
    fn size(self) -> u32 {
        match self {
            Vsz::B => 0,
            Vsz::H => 1,
            Vsz::S => 2,
            Vsz::D => 3,
        }
    }
}

/// Three-register 128-bit vector operations (`Q = 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum V3 {
    Add,
    Sub,
    /// Not `.2d`.
    Mul,
    And,
    /// `a & ~b`.
    Bic,
    Orr,
    Eor,
    /// `d = (d & n) | (~d & m)`.
    Bsl,
    Smin,
    Smax,
    Umin,
    Umax,
    /// Saturating add and subtract (M7.5), all integer sizes.
    Sqadd,
    Uqadd,
    Sqsub,
    Uqsub,
    /// Shift by the signed low byte of each lane of `vm` (M7.5).
    Ushl,
    Sshl,
    Cmeq,
    /// Signed `>`.
    Cmgt,
    /// Signed `>=`.
    Cmge,
    /// Unsigned `>`.
    Cmhi,
    /// Unsigned `>=`.
    Cmhs,
    // Float: only `.4s` and `.2d`.
    Fadd,
    Fsub,
    Fmul,
    Fdiv,
    Fcmeq,
    Fcmge,
    Fcmgt,
}

/// `op vd.T, vn.T, vm.T` (128-bit).
pub fn v3(op: V3, t: Vsz, vd: V, vn: V, vm: V) -> R {
    let float = matches!(op, V3::Fadd | V3::Fsub | V3::Fmul | V3::Fdiv | V3::Fcmeq | V3::Fcmge | V3::Fcmgt);
    if float && !matches!(t, Vsz::S | Vsz::D) {
        return bad(format!("{op:?} needs .4s or .2d lanes"));
    }
    if matches!(op, V3::Mul | V3::Smin | V3::Smax | V3::Umin | V3::Umax) && t == Vsz::D {
        return bad(format!("{op:?} has no .2d form"));
    }
    let base = match op {
        V3::Add => 0x4e20_8400,
        V3::Sub => 0x6e20_8400,
        V3::Mul => 0x4e20_9c00,
        V3::Smin => 0x4e20_6c00,
        V3::Smax => 0x4e20_6400,
        V3::Umin => 0x6e20_6c00,
        V3::Umax => 0x6e20_6400,
        V3::Sqadd => 0x4e20_0c00,
        V3::Uqadd => 0x6e20_0c00,
        V3::Sqsub => 0x4e20_2c00,
        V3::Uqsub => 0x6e20_2c00,
        V3::Ushl => 0x6e20_4400,
        V3::Sshl => 0x4e20_4400,
        V3::Cmeq => 0x6e20_8c00,
        V3::Cmgt => 0x4e20_3400,
        V3::Cmge => 0x4e20_3c00,
        V3::Cmhi => 0x6e20_3400,
        V3::Cmhs => 0x6e20_3c00,
        V3::And => 0x4e20_1c00,
        V3::Bic => 0x4e60_1c00,
        V3::Orr => 0x4ea0_1c00,
        V3::Eor => 0x6e20_1c00,
        V3::Bsl => 0x6e60_1c00,
        V3::Fadd => 0x4e20_d400,
        V3::Fsub => 0x4ea0_d400,
        V3::Fmul => 0x6e20_dc00,
        V3::Fdiv => 0x6e20_fc00,
        V3::Fcmeq => 0x4e20_e400,
        V3::Fcmge => 0x6e20_e400,
        V3::Fcmgt => 0x6ea0_e400,
    };
    let size = match op {
        V3::And | V3::Bic | V3::Orr | V3::Eor | V3::Bsl => 0,
        _ if float => (t == Vsz::D) as u32,
        _ => t.size(),
    };
    Ok(base | size << 22 | vr(vm)? << 16 | vr(vn)? << 5 | vr(vd)?)
}

/// `mov vd.16b, vn.16b`.
pub fn vmov(vd: V, vn: V) -> R {
    v3(V3::Orr, Vsz::B, vd, vn, vn)
}

/// `not vd.16b, vn.16b`.
pub fn vnot(vd: V, vn: V) -> R {
    Ok(0x6e20_5800 | vr(vn)? << 5 | vr(vd)?)
}

/// `neg vd.T, vn.T` (integer lanes).
pub fn vneg(t: Vsz, vd: V, vn: V) -> R {
    Ok(0x6e20_b800 | t.size() << 22 | vr(vn)? << 5 | vr(vd)?)
}

/// `fneg vd.T, vn.T` (`.4s` or `.2d`).
pub fn vfneg(t: Vsz, vd: V, vn: V) -> R {
    if !matches!(t, Vsz::S | Vsz::D) {
        return bad("fneg needs .4s or .2d lanes");
    }
    Ok(0x6ea0_f800 | ((t == Vsz::D) as u32) << 22 | vr(vn)? << 5 | vr(vd)?)
}

fn imm5(t: Vsz) -> u32 {
    1 << t.size()
}

/// `dup vd.T, wn/xn`: every lane from a general register.
pub fn dup_gp(t: Vsz, vd: V, rn: X) -> R {
    Ok(0x4e00_0c00 | imm5(t) << 16 | zr(rn)? << 5 | vr(vd)?)
}

/// `ins vd.T[k], wn/xn` (M7.5): lane `k` from a general register.
pub fn ins_gp(t: Vsz, vd: V, k: u8, rn: X) -> R {
    if u32::from(k) >= 16 >> t.size() {
        return bad(format!("lane {k} out of range"));
    }
    Ok(0x4e00_1c00 | (u32::from(k) << (t.size() + 1) | imm5(t)) << 16 | zr(rn)? << 5 | vr(vd)?)
}

/// `ins vd.T[k], vn.T[0]` (M7.5): lane `k` from lane 0 of `vn`.
pub fn ins_elem0(t: Vsz, vd: V, k: u8, vn: V) -> R {
    if u32::from(k) >= 16 >> t.size() {
        return bad(format!("lane {k} out of range"));
    }
    Ok(0x6e00_0400 | (u32::from(k) << (t.size() + 1) | imm5(t)) << 16 | vr(vn)? << 5 | vr(vd)?)
}

/// `dup vd.T, vn.T[0]`: every lane from lane 0 of `vn` (a float scalar's register).
pub fn dup_elem0(t: Vsz, vd: V, vn: V) -> R {
    Ok(0x4e00_0400 | imm5(t) << 16 | vr(vn)? << 5 | vr(vd)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    const X0: X = X::R(0);
    const X1: X = X::R(1);
    const X2: X = X::R(2);

    /// Known encodings (verified with `llvm-mc -triple=arm64-apple-macos -show-encoding`).
    #[test]
    fn known_encodings() {
        let cases: Vec<(R, u32)> = vec![
            (add_imm(Sz::X, X::Sp, X::Sp, 16, false), 0x910043ff),                             // add sp, sp, #16
            (sub_imm(Sz::X, X::Sp, X::Sp, 1, true), 0xd14007ff),                               // sub sp, sp, #1, lsl #12
            (cmp_imm(Sz::W, X0, 4095), 0x713ffc1f),                                            // cmp w0, #4095
            (add_reg(Sz::X, X0, X1, X2, Shift::Lsl, 3), 0x8b020c20),                           // add x0, x1, x2, lsl #3
            (sub_reg(Sz::W, X0, X1, X2, Shift::Asr, 31), 0x4b827c20),                          // sub w0, w1, w2, asr #31
            (mov_reg(Sz::X, X::R(29), X::Sp), 0),                                              // (rejected below)
            (mov_sp(X::R(29), X::Sp), 0x910003fd),                                             // mov x29, sp
            (op2(Op2::Sdiv, Sz::X, X0, X1, X2), 0x9ac20c20),                                   // sdiv x0, x1, x2
            (msub(Sz::W, X0, X1, X2, X::R(3)), 0x1b028c20),                                    // msub w0, w1, w2, w3
            (sxt(Sz::X, X0, X1, 32), 0x93407c20),                                              // sxtw x0, w1
            (uxt(X0, X1, 8), 0x53001c20),                                                      // uxtb w0, w1
            (lsl_imm(Sz::X, X0, X1, 4), 0xd37cec20),                                           // lsl x0, x1, #4
            (cset(Sz::W, X0, Cond::Lt), 0x1a9fa7e0),                                           // cset w0, lt
            (movw(MovW::Movk, Sz::X, X0, 0xbeef, 3), 0xf2f7dde0),                              // movk x0, #0xbeef, lsl #48
            (ls_uimm(Ls::Ldr(Mem::X), Rt::X(X0), X::Sp, 4088), 0xf947ffe0),                    // ldr x0, [sp, #4088]
            (ls_uimm(Ls::Ldrs(Mem::H, Sz::W), Rt::X(X0), X1, 2), 0x79c00420),                  // ldrsh w0, [x1, #2]
            (ls_simm9(Ls::Str(Mem::D), Rt::V(V(8)), X::R(29), -16), 0xfc1f03a8),               // stur d8, [x29, #-16]
            (pair(false, Idx::Pre, Rt::X(X::R(29)), Rt::X(X::R(30)), X::Sp, -16), 0xa9bf7bfd), // stp x29, x30, [sp, #-16]!
            (pair(true, Idx::Post, Rt::X(X::R(29)), Rt::X(X::R(30)), X::Sp, 16), 0xa8c17bfd),  // ldp x29, x30, [sp], #16
            (b(-4), 0x17ffffff),
            (bl(0), 0x94000000),
            (b_cond(Cond::Ne, 8), 0x54000041),
            (cbz(Sz::X, X::R(5), 12), 0xb4000065),
            (ret(X::R(30)), 0xd65f03c0),
            (brk(1), 0xd4200020),
            (adrp(X::R(16), 0), 0x90000010),
            (fop2(Fop2::Fadd, Fsz::D, V(0), V(1), V(2)), 0x1e622820),
            (fcvt(Fsz::S, V(0), V(1)), 0x1e22c020), // fcvt d0, s1
            (fcmp(Fsz::S, V(1), V(2)), 0x1e222020),
            (float_to_int(Fcvt::Fcvtzs, Sz::W, Fsz::D, X0, V(1)), 0x1e780020), // fcvtzs w0, d1
            (int_to_float(Fcvt::Ucvtf, Fsz::S, Sz::X, V(0), X1), 0x9e230020),  // ucvtf s0, x1
            (fmov_from_gp(Fsz::D, V(0), X1), 0x9e670020),                      // fmov d0, x1
            (fmov_imm(Fsz::D, V(0), 1.0), 0x1e6e1000),                         // fmov d0, #1.0
            (logic_imm(Logic::And, Sz::W, X0, X1, 0xff), 0x12001c20),          // and w0, w1, #0xff
            (logic_imm(Logic::Orr, Sz::X, X0, X::Zr, 0x5555_5555_5555_5555), 0xb200f3e0), // orr x0, xzr, #0x5555...
            // M4
            (clz(Sz::W, X0, X1), 0x5ac01020),
            (clz(Sz::X, X0, X1), 0xdac01020),
            (rbit(Sz::W, X0, X1), 0x5ac00020),
            (rbit(Sz::X, X0, X1), 0xdac00020),
            (rev(Sz::W, X0, X1), 0x5ac00820),
            (rev(Sz::X, X0, X1), 0xdac00c20),
            (rev16(Sz::W, X0, X1), 0x5ac00420),
            (fsqrt(Fsz::S, V(0), V(1)), 0x1e21c020),
            (fsqrt(Fsz::D, V(0), V(1)), 0x1e61c020),
            (blr(X::R(16)), 0xd63f0200),
            (ls_uimm(Ls::Ldr(Mem::X), Rt::X(X0), X0, 0), 0xf9400000), // ldr x0, [x0] (GOT load, before relocation)
        ];
        for (i, (got, want)) in cases.into_iter().enumerate() {
            if want == 0 {
                assert!(got.is_err(), "case {i} should be rejected");
            } else {
                assert_eq!(got, Ok(want), "case {i}: got {got:x?} want {want:#010x}");
            }
        }
    }

    /// Branch displacement limits (M3A): the extreme in-range displacements encode exactly
    /// as `llvm-mc -triple=arm64-apple-macos -show-encoding` does, and one step beyond, or a
    /// misaligned displacement, is an error. Function layout relies on this: an
    /// out-of-range branch fails compilation, it is never encoded wrongly.
    #[test]
    fn branch_range_boundaries() {
        const MIB: i64 = 1 << 20;
        let ok: Vec<(R, u32)> = vec![
            (b_cond(Cond::Ne, MIB - 4), 0x547fffe1),     // b.ne #1048572
            (b_cond(Cond::Ne, -MIB), 0x54800001),        // b.ne #-1048576
            (cbz(Sz::X, X::R(3), MIB - 4), 0xb47fffe3),  // cbz x3, #1048572
            (cbz(Sz::W, X::R(3), -MIB), 0x34800003),     // cbz w3, #-1048576
            (cbnz(Sz::X, X::R(5), MIB - 4), 0xb57fffe5), // cbnz x5, #1048572
            (b(128 * MIB - 4), 0x15ffffff),              // b #134217724
            (b(-128 * MIB), 0x16000000),                 // b #-134217728
            (bl(128 * MIB - 4), 0x95ffffff),             // bl #134217724
            (bl(-128 * MIB), 0x96000000),                // bl #-134217728
        ];
        for (k, (r, want)) in ok.into_iter().enumerate() {
            assert_eq!(r.unwrap_or_else(|e| panic!("case {k}: {e}")), want, "case {k}");
        }
        let bad: Vec<R> = vec![
            b_cond(Cond::Eq, MIB),
            b_cond(Cond::Eq, -MIB - 4),
            b_cond(Cond::Eq, 6),
            cbz(Sz::X, X0, MIB),
            cbz(Sz::X, X0, -MIB - 4),
            cbnz(Sz::W, X0, MIB),
            b(128 * MIB),
            b(-128 * MIB - 4),
            bl(128 * MIB),
            b(2),
        ];
        for (k, r) in bad.into_iter().enumerate() {
            assert!(r.is_err(), "case {k} should be rejected");
        }
    }

    #[test]
    fn invalid_operands_are_errors() {
        assert!(add_imm(Sz::X, X0, X1, 4096, false).is_err());
        assert!(add_reg(Sz::X, X::Sp, X1, X2, Shift::Lsl, 0).is_err());
        assert!(add_reg(Sz::W, X0, X1, X2, Shift::Lsl, 32).is_err());
        assert!(add_reg(Sz::X, X0, X1, X2, Shift::Ror, 1).is_err());
        assert!(subs_imm(Sz::X, X::Sp, X1, 1, false).is_err());
        assert!(movw(MovW::Movz, Sz::W, X0, 1, 2).is_err());
        assert!(movw(MovW::Movz, Sz::X, X0, 0x1_0000, 0).is_err());
        assert!(ls_uimm(Ls::Ldr(Mem::X), Rt::X(X0), X1, 4).is_err());
        assert!(ls_uimm(Ls::Ldr(Mem::X), Rt::X(X0), X1, 32768).is_err());
        assert!(ls_uimm(Ls::Ldr(Mem::X), Rt::X(X0), X1, -8).is_err());
        assert!(ls_uimm(Ls::Ldr(Mem::D), Rt::X(X0), X1, 0).is_err());
        assert!(ls_uimm(Ls::Ldrs(Mem::W, Sz::W), Rt::X(X0), X1, 0).is_err());
        assert!(ls_simm9(Ls::Str(Mem::X), Rt::X(X0), X1, 256).is_err());
        assert!(pair(false, Idx::Pre, Rt::X(X0), Rt::X(X1), X::Sp, 512).is_err());
        assert!(pair(false, Idx::Pre, Rt::X(X0), Rt::X(X1), X::Sp, -12).is_err());
        assert!(pair(true, Idx::Offset, Rt::X(X0), Rt::X(X0), X::Sp, 0).is_err());
        assert!(pair(false, Idx::Post, Rt::X(X0), Rt::V(V(0)), X::Sp, 0).is_err());
        assert!(b(2).is_err());
        assert!(b(1 << 27).is_err());
        assert!(b_cond(Cond::Eq, 1 << 20).is_err());
        assert!(b_cond(Cond::Eq, -(1 << 20)).is_ok());
        assert!(cbz(Sz::X, X::Sp, 0).is_err());
        assert!(brk(0x1_0000).is_err());
        assert!(sxt(Sz::W, X0, X1, 32).is_err());
        assert!(uxt(X0, X1, 32).is_err());
        assert!(lsl_imm(Sz::W, X0, X1, 32).is_err());
        assert!(logic_imm(Logic::And, Sz::X, X0, X1, 0).is_err());
        assert!(logic_imm(Logic::And, Sz::X, X0, X1, u64::MAX).is_err());
        assert!(logic_imm(Logic::And, Sz::W, X0, X1, 0x1_0000_0000).is_err());
        assert!(logic_imm(Logic::And, Sz::X, X0, X1, 0b1011).is_err());
        assert!(logic_imm(Logic::Ands, Sz::X, X::Sp, X1, 0xff).is_err());
        assert!(fmov_imm(Fsz::D, V(0), 0.1).is_err());
        assert!(fmov_imm(Fsz::D, V(0), 0.0).is_err());
        assert!(fop2(Fop2::Fadd, Fsz::S, V(32), V(0), V(0)).is_err());
        assert!(add_imm(Sz::X, X::R(31), X1, 0, false).is_err());
        assert!(cset(Sz::W, X0, Cond::Al).is_err());
    }

    /// Bitmask immediates: every valid encoding decodes back to its value (independent
    /// decoder written from the ARM ARM `DecodeBitMasks` pseudocode), and the encoder
    /// accepts exactly the values the decoder can produce.
    #[test]
    fn bitmask_round_trip() {
        fn decode(n: u32, immr: u32, imms: u32, w: u32) -> Option<u64> {
            let combined = (n << 6) | (!imms & 0x3f);
            if combined == 0 {
                return None;
            }
            let len = 31 - combined.leading_zeros();
            if len < 1 || (1u32 << len) > w {
                return None;
            }
            let levels = (1u32 << len) - 1;
            let s = imms & levels;
            let r = immr & levels;
            if s == levels {
                return None;
            }
            let e = 1u32 << len;
            let emask = if e == 64 { u64::MAX } else { (1u64 << e) - 1 };
            let welem = (1u64 << (s + 1)) - 1;
            let rot = if r == 0 { welem } else { ((welem >> r) | (welem << (e - r))) & emask };
            let mut v = 0u64;
            let mut i = 0;
            while i < w {
                v |= rot << i;
                i += e;
            }
            Some(if w == 64 { v } else { v & 0xffff_ffff })
        }
        let mut seen = std::collections::HashSet::new();
        for (sz, w) in [(Sz::W, 32u32), (Sz::X, 64)] {
            for n in 0..=((w == 64) as u32) {
                for immr in 0..w {
                    for imms in 0..64 {
                        if let Some(v) = decode(n, immr, imms, w) {
                            let enc = bitmask_imm(v, sz).unwrap_or_else(|| panic!("{v:#x} decodable but not encodable"));
                            assert_eq!(decode(enc.0, enc.1, enc.2, w), Some(v), "{v:#x}");
                            seen.insert((w, v));
                        }
                    }
                }
            }
        }
        assert_eq!(seen.iter().filter(|(w, _)| *w == 64).count(), 5334);
        // Sum over element sizes e of e*(e-1): 1302 for 32-bit, plus 64*63 more for 64-bit.
        assert_eq!(seen.iter().filter(|(w, _)| *w == 32).count(), 1302);
        // Random non-members are rejected.
        let mut x = 0x1234_5678_9abc_def0u64;
        for _ in 0..100_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            if !seen.contains(&(64, x)) {
                assert!(bitmask_imm(x, Sz::X).is_none(), "{x:#x}");
            }
        }
    }

    /// Atomic encodings (M7), checked with the clang assembler
    /// (`clang -c -arch arm64 -march=armv8.1-a`, then `otool -tv`/`objdump`).
    #[test]
    fn atomics() {
        let x = |n| X::R(n);
        assert_eq!(ldar(8, x(0), x(1)).unwrap(), 0xc8df_fc20);
        assert_eq!(ldar(1, x(3), X::Sp).unwrap(), 0x08df_ffe3);
        assert_eq!(stlr(8, x(0), x(1)).unwrap(), 0xc89f_fc20);
        assert_eq!(stlr(2, x(5), x(6)).unwrap(), 0x489f_fcc5);
        assert_eq!(lse(Lse::Add, 8, true, true, x(1), x(2), x(0)).unwrap(), 0xf8e1_0002);
        assert_eq!(lse(Lse::Add, 4, false, false, x(1), x(2), x(0)).unwrap(), 0xb821_0002);
        assert_eq!(lse(Lse::Clr, 1, true, false, x(3), x(4), x(5)).unwrap(), 0x38a3_10a4);
        assert_eq!(lse(Lse::Eor, 2, false, true, x(3), x(4), x(5)).unwrap(), 0x7863_20a4);
        assert_eq!(lse(Lse::Set, 8, true, true, X::Zr, x(16), x(17)).unwrap(), 0xf8ff_3230);
        assert_eq!(lse(Lse::Swp, 8, true, true, x(1), x(2), x(0)).unwrap(), 0xf8e1_8002);
        assert_eq!(cas(8, true, true, x(1), x(2), x(0)).unwrap(), 0xc8e1_fc02);
        assert_eq!(cas(4, false, false, x(1), x(2), x(0)).unwrap(), 0x88a1_7c02);
        assert_eq!(cas(1, true, false, x(16), x(15), x(17)).unwrap(), 0x08f0_7e2f);
        assert_eq!(cas(2, false, true, x(16), x(15), x(17)).unwrap(), 0x48b0_fe2f);
        assert_eq!(dmb_ish(false).unwrap(), 0xd503_3bbf);
        assert_eq!(dmb_ish(true).unwrap(), 0xd503_39bf);
        assert!(ldar(16, x(0), x(1)).is_err());
        assert!(lse(Lse::Add, 8, false, false, X::Sp, x(0), x(1)).is_err());
    }

    /// NEON encodings (M7.5), checked with the clang assembler (`clang -c -arch arm64`,
    /// then `otool -t`).
    #[test]
    fn vectors() {
        let v = V;
        let want: [(R, u32); 58] = [
            (frint(0, Fsz::D, v(1), v(2)), 0x1e64_4041),
            (frint(1, Fsz::D, v(3), v(4)), 0x1e64_c083),
            (frint(2, Fsz::S, v(5), v(6)), 0x1e25_40c5),
            (frint(3, Fsz::S, v(7), v(29)), 0x1e25_c3a7),
            (frint(3, Fsz::D, v(0), v(31)), 0x1e65_c3e0),
            (v3(V3::Add, Vsz::B, v(1), v(2), v(3)), 0x4e23_8441),
            (v3(V3::Add, Vsz::D, v(1), v(2), v(3)), 0x4ee3_8441),
            (v3(V3::Sub, Vsz::H, v(4), v(5), v(6)), 0x6e66_84a4),
            (v3(V3::Mul, Vsz::S, v(7), v(8), v(9)), 0x4ea9_9d07),
            (v3(V3::Smin, Vsz::H, v(1), v(2), v(3)), 0x4e63_6c41),
            (v3(V3::Smax, Vsz::B, v(1), v(2), v(3)), 0x4e23_6441),
            (v3(V3::Umin, Vsz::S, v(1), v(2), v(3)), 0x6ea3_6c41),
            (v3(V3::Umax, Vsz::B, v(31), v(30), v(29)), 0x6e3d_67df),
            // Apple Clang 21 (`clang -c`, `otool -t`).
            (v3(V3::Sqadd, Vsz::H, v(1), v(2), v(3)), 0x4e63_0c41),
            (v3(V3::Uqadd, Vsz::B, v(1), v(2), v(3)), 0x6e23_0c41),
            (v3(V3::Sqsub, Vsz::S, v(1), v(2), v(3)), 0x4ea3_2c41),
            (v3(V3::Uqsub, Vsz::D, v(31), v(30), v(29)), 0x6efd_2fdf),
            (v3(V3::Ushl, Vsz::S, v(1), v(2), v(3)), 0x6ea3_4441),
            (ins_gp(Vsz::S, v(1), 2, X::R(3)), 0x4e14_1c61),
            (ins_gp(Vsz::B, v(1), 15, X::R(3)), 0x4e1f_1c61),
            (ins_gp(Vsz::D, v(1), 1, X::R(3)), 0x4e18_1c61),
            (ins_gp(Vsz::H, v(1), 5, X::R(3)), 0x4e16_1c61),
            (ins_elem0(Vsz::S, v(1), 3, v(2)), 0x6e1c_0441),
            (ins_elem0(Vsz::D, v(1), 1, v(2)), 0x6e18_0441),
            (v3(V3::Sshl, Vsz::B, v(1), v(2), v(3)), 0x4e23_4441),
            (v3(V3::Cmeq, Vsz::D, v(1), v(2), v(3)), 0x6ee3_8c41),
            (v3(V3::Cmgt, Vsz::S, v(1), v(2), v(3)), 0x4ea3_3441),
            (v3(V3::Cmge, Vsz::H, v(1), v(2), v(3)), 0x4e63_3c41),
            (v3(V3::Cmhi, Vsz::B, v(1), v(2), v(3)), 0x6e23_3441),
            (v3(V3::Cmhs, Vsz::D, v(1), v(2), v(3)), 0x6ee3_3c41),
            (v3(V3::And, Vsz::S, v(1), v(2), v(3)), 0x4e23_1c41),
            (v3(V3::Bic, Vsz::B, v(1), v(2), v(3)), 0x4e63_1c41),
            (v3(V3::Orr, Vsz::B, v(1), v(2), v(3)), 0x4ea3_1c41),
            (v3(V3::Eor, Vsz::B, v(1), v(2), v(3)), 0x6e23_1c41),
            (v3(V3::Bsl, Vsz::B, v(1), v(2), v(3)), 0x6e63_1c41),
            (v3(V3::Fadd, Vsz::S, v(1), v(2), v(3)), 0x4e23_d441),
            (v3(V3::Fadd, Vsz::D, v(1), v(2), v(3)), 0x4e63_d441),
            (v3(V3::Fsub, Vsz::S, v(1), v(2), v(3)), 0x4ea3_d441),
            (v3(V3::Fmul, Vsz::D, v(1), v(2), v(3)), 0x6e63_dc41),
            (v3(V3::Fdiv, Vsz::S, v(1), v(2), v(3)), 0x6e23_fc41),
            (v3(V3::Fcmeq, Vsz::D, v(1), v(2), v(3)), 0x4e63_e441),
            (v3(V3::Fcmge, Vsz::S, v(1), v(2), v(3)), 0x6e23_e441),
            (v3(V3::Fcmgt, Vsz::D, v(1), v(2), v(3)), 0x6ee3_e441),
            (vmov(v(1), v(2)), 0x4ea2_1c41),
            (vnot(v(1), v(2)), 0x6e20_5841),
            (vneg(Vsz::H, v(1), v(2)), 0x6e60_b841),
            (vfneg(Vsz::D, v(1), v(2)), 0x6ee0_f841),
            (vfneg(Vsz::S, v(1), v(2)), 0x6ea0_f841),
            (dup_gp(Vsz::B, v(1), X::R(2)), 0x4e01_0c41),
            (dup_gp(Vsz::H, v(1), X::R(2)), 0x4e02_0c41),
            (dup_gp(Vsz::S, v(1), X::R(2)), 0x4e04_0c41),
            (dup_gp(Vsz::D, v(1), X::R(2)), 0x4e08_0c41),
            (dup_elem0(Vsz::S, v(1), v(2)), 0x4e04_0441),
            (dup_elem0(Vsz::D, v(1), v(2)), 0x4e08_0441),
            (ls_uimm(Ls::Ldr(Mem::Q), Rt::V(v(1)), X::Sp, 32), 0x3dc0_0be1),
            (ls_uimm(Ls::Str(Mem::Q), Rt::V(v(31)), X::R(2), 65520), 0x3dbf_fc5f),
            (ls_simm9(Ls::Ldr(Mem::Q), Rt::V(v(1)), X::R(3), -16), 0x3cdf_0061),
            (ls_simm9(Ls::Str(Mem::Q), Rt::V(v(2)), X::R(4), 8), 0x3c80_8082),
        ];
        for (k, (got, w)) in want.into_iter().enumerate() {
            assert_eq!(got.unwrap(), w, "case {k}");
        }
        assert!(v3(V3::Mul, Vsz::D, v(1), v(2), v(3)).is_err());
        assert!(v3(V3::Fadd, Vsz::H, v(1), v(2), v(3)).is_err());
        assert!(ls_uimm(Ls::Ldr(Mem::Q), Rt::V(v(1)), X::Sp, 8).is_err());
    }

    #[test]
    fn fp_imm8_round_trip() {
        for imm8 in 0..256u32 {
            // VFPExpandImm for double.
            let sign = (imm8 >> 7) as u64;
            let b = (imm8 >> 6) & 1;
            let exp = ((!b & 1) << 10) | (if b == 1 { 0xff } else { 0 }) << 2 | ((imm8 >> 4) & 3);
            let frac = ((imm8 & 0xf) as u64) << 48;
            let v = f64::from_bits(sign << 63 | (exp as u64) << 52 | frac);
            assert_eq!(fp_imm8(v), Some(imm8), "{v}");
        }
    }
}
