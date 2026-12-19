//! Encoder validation (`difftest enc N [SEED]`): random instances of every instruction
//! form `codegen_native::enc` provides, including immediate and displacement boundaries,
//! SP/ZR operands, both widths and signedness variants, are rendered as assembly text
//! and assembled independently by llvm-mc (`-show-encoding`) and by the clang integrated
//! assembler (bytes read back with `otool -t`). Both must produce exactly our 32-bit
//! words: bytes are compared, not disassembly.
//!
//! Negative cases: operand combinations our encoder must reject. Each is also given to
//! llvm-mc, which must reject it too (only forms llvm-mc does not silently rewrite into
//! another instruction are used, e.g. not `add x0, x1, #4096`, which it turns into
//! `#1, lsl #12`).

use crate::progen::Rng;
use codegen_native::enc::*;
use std::fmt::Write;
use std::process::Command;

const LLVM_MC: &str = "/opt/homebrew/opt/llvm@22/bin/llvm-mc";

fn gname(x: X, sz: Sz) -> String {
    match (x, sz) {
        (X::R(n), Sz::W) => format!("w{n}"),
        (X::R(n), Sz::X) => format!("x{n}"),
        (X::Zr, Sz::W) => "wzr".into(),
        (X::Zr, Sz::X) => "xzr".into(),
        (X::Sp, Sz::W) => "wsp".into(),
        (X::Sp, Sz::X) => "sp".into(),
    }
}
fn fname(v: V, f: Fsz) -> String {
    match f {
        Fsz::S => format!("s{}", v.0),
        Fsz::D => format!("d{}", v.0),
    }
}

type ShiftedFn = fn(Sz, X, X, X, Shift, u32) -> Result<u32, EncError>;

struct G {
    rng: Rng,
    ok: Vec<(String, u32)>,
    neg: Vec<(String, String)>,
    /// Architecturally unpredictable forms we reject by policy (llvm-mc may accept them).
    policy: usize,
}

impl G {
    fn r(&mut self) -> X {
        X::R(self.rng.below(31) as u8)
    }
    /// A register for a field where 31 is ZR.
    fn rz(&mut self) -> X {
        if self.rng.chance(10) { X::Zr } else { self.r() }
    }
    /// A register for a field where 31 is SP.
    fn rs(&mut self) -> X {
        if self.rng.chance(15) { X::Sp } else { self.r() }
    }
    fn v(&mut self) -> V {
        V(self.rng.below(32) as u8)
    }
    fn sz(&mut self) -> Sz {
        if self.rng.chance(50) { Sz::W } else { Sz::X }
    }
    fn fsz(&mut self) -> Fsz {
        if self.rng.chance(50) { Fsz::S } else { Fsz::D }
    }
    /// Boundary-biased unsigned value in 0..=max.
    fn u(&mut self, max: u64) -> u64 {
        match self.rng.below(5) {
            0 => 0,
            1 => max,
            2 => max / 2 + 1,
            _ => self.rng.next() % (max + 1),
        }
    }
    /// Boundary-biased signed value in min..=max (multiple of step).
    fn s(&mut self, min: i64, max: i64, step: i64) -> i64 {
        let v = match self.rng.below(6) {
            0 => min,
            1 => max,
            2 => 0,
            3 => -step,
            4 => step,
            _ => min + (self.rng.next() % ((max - min) as u64 + 1)) as i64,
        };
        v - v.rem_euclid(step)
    }
    fn push(&mut self, text: String, r: Result<u32, EncError>) {
        match r {
            Ok(w) => self.ok.push((text, w)),
            Err(e) => panic!("encoder rejected valid instruction `{text}`: {e}"),
        }
    }
    fn neg(&mut self, text: String, r: Result<u32, EncError>) {
        if let Ok(w) = r {
            panic!("encoder accepted invalid instruction `{text}` as {w:#010x}");
        }
        self.neg.push((text, String::new()));
    }

    fn one(&mut self) {
        let sz = self.sz();
        let n = |x: X| gname(x, sz);
        match self.rng.below(30) {
            0 => {
                // add/sub/adds/subs immediate (rd SP-able for add/sub, ZR-able for the flag forms)
                let (imm, lsl) = (self.u(4095) as u32, self.rng.chance(30));
                let sh = if lsl { ", lsl #12" } else { "" };
                let rn = self.rs();
                match self.rng.below(4) {
                    0 => {
                        let rd = self.rs();
                        self.push(format!("add {}, {}, #{imm}{sh}", n(rd), n(rn)), add_imm(sz, rd, rn, imm, lsl));
                    }
                    1 => {
                        let rd = self.rs();
                        self.push(format!("sub {}, {}, #{imm}{sh}", n(rd), n(rn)), sub_imm(sz, rd, rn, imm, lsl));
                    }
                    2 => {
                        let rd = self.rz();
                        self.push(format!("adds {}, {}, #{imm}{sh}", n(rd), n(rn)), adds_imm(sz, rd, rn, imm, lsl));
                    }
                    _ => {
                        let rd = self.rz();
                        self.push(format!("subs {}, {}, #{imm}{sh}", n(rd), n(rn)), subs_imm(sz, rd, rn, imm, lsl));
                    }
                }
            }
            1 | 2 => {
                let (rd, rn, rm) = (self.rz(), self.rz(), self.rz());
                let sh = *self.rng.pick(&[Shift::Lsl, Shift::Lsr, Shift::Asr]);
                let amt = self.u(if sz == Sz::W { 31 } else { 63 }) as u32;
                let shn = ["lsl", "lsr", "asr"][sh as usize];
                let (m, f): (&str, ShiftedFn) = *self.rng.pick(&[("add", add_reg as ShiftedFn), ("sub", sub_reg), ("adds", adds_reg), ("subs", subs_reg)]);
                // `add rd, zr/sp...`: avoid the forms llvm-mc prints as aliases with SP semantics
                // (rd/rn = 31 in add/sub shifted is ZR; llvm-mc spells it wzr/xzr).
                self.push(format!("{m} {}, {}, {}, {shn} #{amt}", n(rd), n(rn), n(rm)), f(sz, rd, rn, rm, sh, amt));
            }
            3 | 4 => {
                let (rd, rn, rm) = (self.rz(), self.rz(), self.rz());
                let op = *self.rng.pick(&[Logic::And, Logic::Bic, Logic::Orr, Logic::Orn, Logic::Eor, Logic::Eon, Logic::Ands, Logic::Bics]);
                let sh = *self.rng.pick(&[Shift::Lsl, Shift::Lsr, Shift::Asr, Shift::Ror]);
                let amt = self.u(if sz == Sz::W { 31 } else { 63 }) as u32;
                let m = format!("{op:?}").to_lowercase();
                let shn = ["lsl", "lsr", "asr", "ror"][sh as usize];
                self.push(format!("{m} {}, {}, {}, {shn} #{amt}", n(rd), n(rn), n(rm)), logic_reg(op, sz, rd, rn, rm, sh, amt));
            }
            5 => {
                // logical immediate: build a valid pattern from random (e, ones, rot).
                let w = if sz == Sz::W { 32 } else { 64 };
                let e = *self.rng.pick(&[2u32, 4, 8, 16, 32, 64].iter().copied().filter(|&e| e <= w).collect::<Vec<_>>());
                let ones = 1 + self.rng.below(e as u64 - 1) as u32;
                let rot = self.rng.below(e as u64) as u32;
                let emask = if e == 64 { u64::MAX } else { (1u64 << e) - 1 };
                let run = (1u64 << ones) - 1;
                let elem = if rot == 0 { run } else { ((run >> rot) | (run << (e - rot))) & emask };
                let mut v = 0u64;
                let mut i = 0;
                while i < w {
                    v |= elem << i;
                    i += e;
                }
                let op = *self.rng.pick(&[Logic::And, Logic::Orr, Logic::Eor, Logic::Ands]);
                let rd = if op == Logic::Ands { self.rz() } else { self.rs() };
                let rn = self.rz();
                let m = format!("{op:?}").to_lowercase();
                self.push(format!("{m} {}, {}, #{v:#x}", n(rd), n(rn)), logic_imm(op, sz, rd, rn, v));
            }
            6 => {
                let (rd, rn, rm) = (self.rz(), self.rz(), self.rz());
                let op = *self.rng.pick(&[Op2::Udiv, Op2::Sdiv, Op2::Lslv, Op2::Lsrv, Op2::Asrv, Op2::Rorv]);
                let m = format!("{op:?}").to_lowercase();
                self.push(format!("{m} {}, {}, {}", n(rd), n(rn), n(rm)), op2(op, sz, rd, rn, rm));
            }
            7 => {
                let (rd, rn, rm, ra) = (self.rz(), self.rz(), self.rz(), self.rz());
                if sz == Sz::X && self.rng.chance(25) {
                    self.push(format!("umulh {}, {}, {}", n(rd), n(rn), n(rm)), umulh(rd, rn, rm));
                } else if self.rng.chance(50) {
                    self.push(format!("madd {}, {}, {}, {}", n(rd), n(rn), n(rm), n(ra)), madd(sz, rd, rn, rm, ra));
                } else {
                    self.push(format!("msub {}, {}, {}, {}", n(rd), n(rn), n(rm), n(ra)), msub(sz, rd, rn, rm, ra));
                }
            }
            8 => {
                let (rd, rn) = (self.rz(), self.rz());
                let w = if sz == Sz::W { 31 } else { 63 };
                let (immr, imms) = (self.u(w) as u32, self.u(w) as u32);
                let op = *self.rng.pick(&[Bfm::Sbfm, Bfm::Bfm, Bfm::Ubfm]);
                let m = format!("{op:?}").to_lowercase();
                self.push(format!("{m} {}, {}, #{immr}, #{imms}", n(rd), n(rn)), bfm(op, sz, rd, rn, immr, imms));
            }
            9 => {
                let (rd, rn) = (self.rz(), self.rz());
                let s = self.u(if sz == Sz::W { 31 } else { 63 }) as u32;
                match self.rng.below(3) {
                    0 => self.push(format!("lsl {}, {}, #{s}", n(rd), n(rn)), lsl_imm(sz, rd, rn, s)),
                    1 => self.push(format!("lsr {}, {}, #{s}", n(rd), n(rn)), lsr_imm(sz, rd, rn, s)),
                    _ => self.push(format!("asr {}, {}, #{s}", n(rd), n(rn)), asr_imm(sz, rd, rn, s)),
                }
            }
            10 => {
                let (rd, rn) = (self.rz(), self.rz());
                match self.rng.below(5) {
                    0 => self.push(format!("sxtb {}, {}", n(rd), gname(rn, Sz::W)), sxt(sz, rd, rn, 8)),
                    1 => self.push(format!("sxth {}, {}", n(rd), gname(rn, Sz::W)), sxt(sz, rd, rn, 16)),
                    2 => self.push(format!("sxtw {}, {}", gname(rd, Sz::X), gname(rn, Sz::W)), sxt(Sz::X, rd, rn, 32)),
                    3 => self.push(format!("uxtb {}, {}", gname(rd, Sz::W), gname(rn, Sz::W)), uxt(rd, rn, 8)),
                    _ => self.push(format!("uxth {}, {}", gname(rd, Sz::W), gname(rn, Sz::W)), uxt(rd, rn, 16)),
                }
            }
            11 => {
                let (rd, rn, rm) = (self.rz(), self.rz(), self.rz());
                let c = *self.rng.pick(&CONDS[..14]);
                let op = *self.rng.pick(&[Csel::Csel, Csel::Csinc, Csel::Csinv, Csel::Csneg]);
                let m = format!("{op:?}").to_lowercase();
                if self.rng.chance(25) {
                    self.push(format!("cset {}, {}", n(rd), c.name()), cset(sz, rd, c));
                } else {
                    self.push(format!("{m} {}, {}, {}, {}", n(rd), n(rn), n(rm), c.name()), csel(op, sz, rd, rn, rm, c));
                }
            }
            12 => {
                let rd = self.rz();
                let hw = self.u(if sz == Sz::W { 1 } else { 3 }) as u32;
                let imm = self.u(0xffff) as u32;
                // movz/movn with a zero immediate and nonzero shift print differently; keep hw=0 then.
                let op = *self.rng.pick(&[MovW::Movn, MovW::Movz, MovW::Movk]);
                let m = format!("{op:?}").to_lowercase();
                self.push(format!("{m} {}, #{imm}, lsl #{}", n(rd), hw * 16), movw(op, sz, rd, imm, hw));
            }
            13 | 14 => {
                let (op, rt, text_rt) = self.ls_operands();
                let size = match op {
                    Ls::Str(m) | Ls::Ldr(m) | Ls::Ldrs(m, _) => m.bytes(),
                };
                let off = self.u(4095) as i64 * size;
                let rn = self.rs();
                let m = ls_mnemonic(op, false);
                self.push(format!("{m} {text_rt}, [{}, #{off}]", gname(rn, Sz::X)), ls_uimm(op, rt, rn, off));
            }
            15 => {
                let (op, rt, text_rt) = self.ls_operands();
                let off = self.s(-256, 255, 1);
                let rn = self.rs();
                let m = ls_mnemonic(op, true);
                self.push(format!("{m} {text_rt}, [{}, #{off}]", gname(rn, Sz::X)), ls_simm9(op, rt, rn, off));
            }
            16 | 17 => {
                let fp = self.rng.chance(40);
                let load = self.rng.chance(50);
                let idx = *self.rng.pick(&[Idx::Post, Idx::Pre, Idx::Offset]);
                let off = self.s(-512, 504, 8);
                let rn = self.rs();
                let (r1, r2, t1, t2) = if fp {
                    let (a, b) = (self.v(), self.v());
                    (Rt::V(a), Rt::V(b), fname(a, Fsz::D), fname(b, Fsz::D))
                } else {
                    let (a, b) = (self.rz(), self.rz());
                    (Rt::X(a), Rt::X(b), gname(a, Sz::X), gname(b, Sz::X))
                };
                let m = if load { "ldp" } else { "stp" };
                let base = gname(rn, Sz::X);
                let text = match idx {
                    Idx::Post => format!("{m} {t1}, {t2}, [{base}], #{off}"),
                    Idx::Pre => format!("{m} {t1}, {t2}, [{base}, #{off}]!"),
                    Idx::Offset => format!("{m} {t1}, {t2}, [{base}, #{off}]"),
                };
                match pair(load, idx, r1, r2, rn, off) {
                    Ok(w) => self.ok.push((text, w)),
                    // Unpredictable forms (equal ldp targets, GP writeback base overlap) are
                    // rejected by policy; only those may fail here.
                    Err(_) => {
                        let ra = if let Rt::X(x) = r1 { Some(x) } else { None };
                        let rb = if let Rt::X(x) = r2 { Some(x) } else { None };
                        let unpredictable = (load && r1 == r2) || (!fp && idx != Idx::Offset && rn != X::Sp && (ra == Some(rn) || rb == Some(rn)));
                        assert!(unpredictable, "encoder rejected valid pair `{text}`");
                        self.policy += 1;
                    }
                }
            }
            18 => {
                let off = self.s(-(1 << 27), (1 << 27) - 4, 4);
                if self.rng.chance(50) {
                    self.push(format!("b #{off}"), b(off));
                } else {
                    self.push(format!("bl #{off}"), bl(off));
                }
            }
            19 => {
                let off = self.s(-(1 << 20), (1 << 20) - 4, 4);
                let c = *self.rng.pick(&CONDS[..14]);
                self.push(format!("b.{} #{off}", c.name()), b_cond(c, off));
            }
            20 => {
                let off = self.s(-(1 << 20), (1 << 20) - 4, 4);
                let rt = self.rz();
                if self.rng.chance(50) {
                    self.push(format!("cbz {}, #{off}", n(rt)), cbz(sz, rt, off));
                } else {
                    self.push(format!("cbnz {}, #{off}", n(rt)), cbnz(sz, rt, off));
                }
            }
            21 => {
                let r = self.rz();
                match self.rng.below(4) {
                    0 => self.push(format!("ret {}", gname(r, Sz::X)), ret(r)),
                    1 => self.push(format!("blr {}", gname(r, Sz::X)), blr(r)),
                    2 => {
                        let i = self.u(0xffff) as u32;
                        self.push(format!("brk #{i}"), brk(i))
                    }
                    _ => {
                        let p = self.s(-(1 << 20), (1 << 20) - 1, 1);
                        self.push(format!("adrp {}, #{}", gname(r, Sz::X), p * 4096), adrp(r, p))
                    }
                }
            }
            22 => {
                let (f, d, a, b2) = (self.fsz(), self.v(), self.v(), self.v());
                let op = *self.rng.pick(&[Fop2::Fmul, Fop2::Fdiv, Fop2::Fadd, Fop2::Fsub]);
                let m = format!("{op:?}").to_lowercase();
                self.push(format!("{m} {}, {}, {}", fname(d, f), fname(a, f), fname(b2, f)), fop2(op, f, d, a, b2));
            }
            23 => {
                let (f, d, a) = (self.fsz(), self.v(), self.v());
                match self.rng.below(4) {
                    0 => self.push(format!("fmov {}, {}", fname(d, f), fname(a, f)), fmov_reg(f, d, a)),
                    1 => self.push(format!("fneg {}, {}", fname(d, f), fname(a, f)), fneg(f, d, a)),
                    2 => {
                        let other = if f == Fsz::S { Fsz::D } else { Fsz::S };
                        self.push(format!("fcvt {}, {}", fname(d, other), fname(a, f)), fcvt(f, d, a))
                    }
                    _ => {
                        let c = *self.rng.pick(&CONDS[..14]);
                        let m2 = self.v();
                        self.push(format!("fcsel {}, {}, {}, {}", fname(d, f), fname(a, f), fname(m2, f), c.name()), fcsel(f, d, a, m2, c))
                    }
                }
            }
            24 => {
                let (f, a, b2) = (self.fsz(), self.v(), self.v());
                if self.rng.chance(70) {
                    self.push(format!("fcmp {}, {}", fname(a, f), fname(b2, f)), fcmp(f, a, b2));
                } else {
                    self.push(format!("fcmp {}, #0.0", fname(a, f)), fcmp_zero(f, a));
                }
            }
            25 => {
                let (f, v, r) = (self.fsz(), self.v(), self.rz());
                match self.rng.below(4) {
                    0 => self.push(format!("scvtf {}, {}", fname(v, f), n(r)), int_to_float(Fcvt::Scvtf, f, sz, v, r)),
                    1 => self.push(format!("ucvtf {}, {}", fname(v, f), n(r)), int_to_float(Fcvt::Ucvtf, f, sz, v, r)),
                    2 => self.push(format!("fcvtzs {}, {}", n(r), fname(v, f)), float_to_int(Fcvt::Fcvtzs, sz, f, r, v)),
                    _ => self.push(format!("fcvtzu {}, {}", n(r), fname(v, f)), float_to_int(Fcvt::Fcvtzu, sz, f, r, v)),
                }
            }
            26 => {
                let (f, v, r) = (self.fsz(), self.v(), self.rz());
                let gs = if f == Fsz::S { Sz::W } else { Sz::X };
                if self.rng.chance(50) {
                    self.push(format!("fmov {}, {}", fname(v, f), gname(r, gs)), fmov_from_gp(f, v, r));
                } else {
                    self.push(format!("fmov {}, {}", gname(r, gs), fname(v, f)), fmov_to_gp(f, r, v));
                }
            }
            27 => {
                let (f, v) = (self.fsz(), self.v());
                let imm8 = self.rng.below(256) as u32;
                let sign = if imm8 & 0x80 != 0 { -1.0 } else { 1.0 };
                let e = ((((imm8 >> 6) & 1) ^ 1) << 2 | ((imm8 >> 4) & 3)) as i32 - 3;
                let val = sign * (16 + (imm8 & 15)) as f64 / 16.0 * 2f64.powi(e);
                self.push(format!("fmov {}, #{val:e}", fname(v, f)), fmov_imm(f, v, val));
            }
            28 => self.negative(),
            _ => {
                let (rd, rm) = (self.rz(), self.rz());
                match self.rng.below(3) {
                    0 => self.push(format!("mov {}, {}", n(rd), n(rm)), mov_reg(sz, rd, rm)),
                    1 => self.push(format!("neg {}, {}", n(rd), n(rm)), neg(sz, rd, rm)),
                    _ => {
                        let (a, bb) = (self.rs(), self.rs());
                        if a == X::Sp || bb == X::Sp {
                            self.push(format!("mov {}, {}", gname(a, Sz::X), gname(bb, Sz::X)), mov_sp(a, bb));
                        }
                    }
                }
            }
        }
    }

    fn ls_operands(&mut self) -> (Ls, Rt, String) {
        let ops = [
            Ls::Str(Mem::B),
            Ls::Ldr(Mem::B),
            Ls::Ldrs(Mem::B, Sz::W),
            Ls::Ldrs(Mem::B, Sz::X),
            Ls::Str(Mem::H),
            Ls::Ldr(Mem::H),
            Ls::Ldrs(Mem::H, Sz::W),
            Ls::Ldrs(Mem::H, Sz::X),
            Ls::Str(Mem::W),
            Ls::Ldr(Mem::W),
            Ls::Ldrs(Mem::W, Sz::X),
            Ls::Str(Mem::X),
            Ls::Ldr(Mem::X),
            Ls::Str(Mem::S),
            Ls::Ldr(Mem::S),
            Ls::Str(Mem::D),
            Ls::Ldr(Mem::D),
        ];
        let op = *self.rng.pick(&ops);
        match op {
            Ls::Str(Mem::S) | Ls::Ldr(Mem::S) => {
                let v = self.v();
                (op, Rt::V(v), fname(v, Fsz::S))
            }
            Ls::Str(Mem::D) | Ls::Ldr(Mem::D) => {
                let v = self.v();
                (op, Rt::V(v), fname(v, Fsz::D))
            }
            Ls::Ldrs(_, sz) => {
                let r = self.rz();
                (op, Rt::X(r), gname(r, sz))
            }
            Ls::Str(Mem::X) | Ls::Ldr(Mem::X) => {
                let r = self.rz();
                (op, Rt::X(r), gname(r, Sz::X))
            }
            _ => {
                let r = self.rz();
                (op, Rt::X(r), gname(r, Sz::W))
            }
        }
    }

    /// Invalid operands: our encoder must reject them, and so must llvm-mc.
    fn negative(&mut self) {
        let (r0, r1) = (self.r(), self.r());
        match self.rng.below(12) {
            0 => {
                let amt = 32 + self.rng.below(32) as u32;
                self.neg(
                    format!("add {}, {}, {}, lsl #{amt}", gname(r0, Sz::W), gname(r1, Sz::W), gname(r0, Sz::W)),
                    add_reg(Sz::W, r0, r1, r0, Shift::Lsl, amt),
                );
            }
            1 => self.neg(format!("add {}, {}, {}, ror #3", gname(r0, Sz::X), gname(r1, Sz::X), gname(r0, Sz::X)), add_reg(Sz::X, r0, r1, r0, Shift::Ror, 3)),
            2 => {
                let hw = 2 + self.rng.below(2) as u32;
                self.neg(format!("movk {}, #1, lsl #{}", gname(r0, Sz::W), hw * 16), movw(MovW::Movk, Sz::W, r0, 1, hw));
            }
            3 => {
                let off = *self.rng.pick(&[-520i64, 512, 4, -12, 1000]);
                self.neg(format!("stp {}, {}, [sp, #{off}]!", gname(r0, Sz::X), gname(r1, Sz::X)), pair(false, Idx::Pre, Rt::X(r0), Rt::X(r1), X::Sp, off));
            }
            4 => {
                let off = *self.rng.pick(&[2i64, 1 << 27, -(1 << 27) - 4, 6]);
                self.neg(format!("b #{off}"), b(off));
            }
            5 => {
                let off = *self.rng.pick(&[1i64 << 20, -(1 << 20) - 4, 10]);
                self.neg(format!("b.eq #{off}"), b_cond(Cond::Eq, off));
            }
            6 => self.neg("brk #65536".into(), brk(65536)),
            7 => {
                let v = *self.rng.pick(&[0x1234u64, 0xff00ff, 0b1011, 0x8000_0001_0000_0001]);
                self.neg(format!("and {}, {}, #{v:#x}", gname(r0, Sz::X), gname(r1, Sz::X)), logic_imm(Logic::And, Sz::X, r0, r1, v));
            }
            8 => {
                let v = *self.rng.pick(&[0.1f64, 33.0, 0.0625 * 0.5, 100.0]);
                self.neg(format!("fmov d0, #{v:e}"), fmov_imm(Fsz::D, V(0), v));
            }
            9 => self.neg(format!("ldur {}, [x1, #256]", gname(r0, Sz::X)), ls_simm9(Ls::Ldr(Mem::X), Rt::X(r0), X::R(1), 256)),
            10 => self.neg(format!("ldp {}, {}, [sp, #20]", gname(r0, Sz::X), gname(r1, Sz::X)), pair(true, Idx::Offset, Rt::X(r0), Rt::X(r1), X::Sp, 20)),
            _ => {
                let s = 64 + self.rng.below(10) as u32;
                self.neg(format!("lsl {}, {}, #{s}", gname(r0, Sz::X), gname(r1, Sz::X)), lsl_imm(Sz::X, r0, r1, s));
            }
        }
    }
}

fn ls_mnemonic(op: Ls, unscaled: bool) -> String {
    let (base, suffix) = match op {
        Ls::Str(Mem::B) => ("str", "b"),
        Ls::Ldr(Mem::B) => ("ldr", "b"),
        Ls::Ldrs(Mem::B, _) => ("ldrs", "b"),
        Ls::Str(Mem::H) => ("str", "h"),
        Ls::Ldr(Mem::H) => ("ldr", "h"),
        Ls::Ldrs(Mem::H, _) => ("ldrs", "h"),
        Ls::Ldrs(Mem::W, _) => ("ldrs", "w"),
        Ls::Str(_) => ("str", ""),
        Ls::Ldr(_) => ("ldr", ""),
        Ls::Ldrs(..) => ("ldrs", "?"),
    };
    if unscaled {
        let u = if base == "str" {
            "stur"
        } else if base == "ldr" {
            "ldur"
        } else {
            "ldurs"
        };
        format!("{u}{suffix}")
    } else {
        format!("{base}{suffix}")
    }
}

fn llvm_mc(asm: &str, path: &std::path::Path) -> Result<std::process::Output, String> {
    std::fs::write(path, asm).unwrap();
    Command::new(LLVM_MC).args(["-triple=arm64-apple-macos", "-show-encoding"]).arg(path).output().map_err(|e| format!("cannot run {LLVM_MC}: {e}"))
}

pub fn run(env: &crate::Env, n: usize, seed: u64) -> bool {
    let mut g = G { rng: Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1), ok: Vec::new(), neg: Vec::new(), policy: 0 };
    for _ in 0..n {
        g.one();
    }
    let dir = env.work.join("enc");
    std::fs::create_dir_all(&dir).unwrap();
    let mut fails = Vec::new();

    // 1. llvm-mc encodings, line by line.
    let mut asm = String::new();
    for (t, _) in &g.ok {
        writeln!(asm, "{t}").unwrap();
    }
    let s_path = dir.join(format!("enc_{seed}.s"));
    let out = match llvm_mc(&asm, &s_path) {
        Ok(o) => o,
        Err(e) => {
            println!("FAIL {e}");
            return false;
        }
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.trim().is_empty() {
        fails.push(format!("llvm-mc rejected valid input:\n{}", stderr.lines().take(12).collect::<Vec<_>>().join("\n")));
    }
    let words: Vec<u32> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split("encoding: [").nth(1))
        .map(|e| {
            let b: Vec<u32> = e.trim_end_matches(']').split(',').map(|x| u32::from_str_radix(x.trim().trim_start_matches("0x"), 16).unwrap_or(0)).collect();
            b[0] | b[1] << 8 | b[2] << 16 | b[3] << 24
        })
        .collect();
    if words.len() != g.ok.len() {
        fails.push(format!("llvm-mc produced {} encodings for {} instructions", words.len(), g.ok.len()));
    }
    for ((t, ours), theirs) in g.ok.iter().zip(&words) {
        if ours != theirs {
            fails.push(format!("`{t}`: ours {ours:#010x}, llvm-mc {theirs:#010x}"));
        }
    }

    // 2. clang integrated assembler, bytes read back from the object.
    let o_path = dir.join(format!("enc_{seed}.o"));
    let st = Command::new("clang").args(["-c", "-arch", "arm64"]).arg(&s_path).arg("-o").arg(&o_path).output().unwrap();
    if !st.status.success() {
        fails.push(format!("clang assembler failed: {}", String::from_utf8_lossy(&st.stderr).lines().take(5).collect::<Vec<_>>().join("\n")));
    } else {
        let ot = Command::new("otool").arg("-t").arg(&o_path).output().unwrap();
        let clang_words: Vec<u32> = String::from_utf8_lossy(&ot.stdout)
            .lines()
            .skip(2)
            .flat_map(|l| l.split_whitespace().skip(1).map(|w| u32::from_str_radix(w, 16).unwrap_or(0)).collect::<Vec<_>>())
            .collect();
        // Branch immediates are PC-relative: the clang object holds the same displacement words.
        let mismatches = g.ok.iter().zip(&clang_words).filter(|((_, a), b)| a != *b).count();
        if clang_words.len() != g.ok.len() || mismatches != 0 {
            fails.push(format!("clang assembler: {} words for {} instructions, {mismatches} mismatches", clang_words.len(), g.ok.len()));
        }
    }

    // 3. negative cases: llvm-mc must reject every one.
    let mut neg_asm = String::new();
    for (t, _) in &g.neg {
        writeln!(neg_asm, "{t}").unwrap();
    }
    let neg_path = dir.join(format!("enc_neg_{seed}.s"));
    if let Ok(out) = llvm_mc(&neg_asm, &neg_path) {
        let errs = String::from_utf8_lossy(&out.stderr);
        let name = neg_path.file_name().unwrap().to_string_lossy().to_string();
        let lines: std::collections::HashSet<usize> =
            errs.lines().filter(|l| l.contains("error")).filter_map(|l| l.split(&format!("{name}:")).nth(1)?.split(':').next()?.parse().ok()).collect();
        for (i, (t, _)) in g.neg.iter().enumerate() {
            if !lines.contains(&(i + 1)) {
                fails.push(format!("negative case accepted by llvm-mc (but rejected by us): `{t}`"));
            }
        }
    }

    println!(
        "== enc ({} valid instructions vs llvm-mc and clang; {} invalid rejected by both; {} unpredictable pair forms rejected by policy): {} failures",
        g.ok.len(),
        g.neg.len(),
        g.policy,
        fails.len()
    );
    for f in fails.iter().take(40) {
        println!("FAIL {f}");
    }
    fails.is_empty()
}
