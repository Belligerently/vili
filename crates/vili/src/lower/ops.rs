//! Scalar operators: comparisons, arithmetic and numeric conversions (moved from
//! `lower.rs`, M4).

use super::*;

impl<'a> Lower<'a> {
    /// Comparison of two values of type `t` (scalars, strings; slices and unions against
    /// nil).
    pub(super) fn compare_v(&mut self, op: BinaryOp, t: TypeId, a: V, b: V) -> ValueId {
        if self.tt.is_wide_bit_set(t) {
            return self.wbs_compare(op, t, a, b);
        }
        if is_wide(t) {
            return self.wide_compare(op, t, a, b);
        }
        let mem_side = |a: V, b: V| match (a, b) {
            (V::M(p), _) | (_, V::M(p)) => p,
            _ => unreachable!("comparison against nil without an aggregate side"),
        };
        let eq_cc = if op == BinaryOp::Eq { IntCC::Eq } else { IntCC::Ne };
        // Complex and quaternion values: every component equal (upstream `lb_emit_comp`), as
        // in the equality procedure of a record holding one (M5.5 hardening: an internal
        // error, upstream test `equal_proc_dependencies`). `f16` components compare as `f32`.
        if t.is_complex_like() && matches!(op, BinaryOp::Eq | BinaryOp::NotEq) {
            let (n, et) = super::numconv::components(t.native());
            let mut all: Option<ValueId> = None;
            for k in 0..n {
                let (x, y) = (self.component(t, a, k), self.component(t, b, k));
                let (x, y, ct) = if et.core() == Core::F16 {
                    (self.ext_convert(TypeId::F16, TypeId::F32, x), self.ext_convert(TypeId::F16, TypeId::F32, y), TypeId::F32)
                } else {
                    (x, y, et)
                };
                let c = self.compare_v(BinaryOp::Eq, ct, x, y);
                all = Some(match all {
                    Some(r) => self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: r, b: c }, Ty::I8),
                    None => c,
                });
            }
            let eq = all.expect("components");
            if op == BinaryOp::NotEq {
                let one = self.iconst(Ty::I8, 1);
                return self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I8, a: eq, b: one }, Ty::I8);
            }
            return eq;
        }
        // An `#soa` slice or dynamic array against nil (M7, upstream
        // `lb_emit_comp_against_nil`): its first column's pointer (its `len`, or `cap`, with
        // no column).
        if let Some((_, cols)) = self.soa_info(t)
            && !matches!((a, b), (V::M(_), V::M(_)))
        {
            let m = mem_side(a, b);
            let d = if cols > 0 {
                self.load(Ty::I64, m, 0)
            } else if self.soa_info(t).is_some_and(|(s, _)| s.kind == crate::types::SoaKind::Dynamic) {
                self.soa_cap(t, m)
            } else {
                self.soa_len(t, m)
            };
            let z = self.iconst(Ty::I64, 0);
            return self.b.ins(InstKind::Icmp { cc: eq_cc, ty: Ty::I64, a: d, b: z }, Ty::I8);
        }
        // Two aggregates (a nil operand is a scalar constant).
        if matches!(t.core(), Core::Struct | Core::Array | Core::EnumArray | Core::Union | Core::BitField | Core::SoaPointer)
            && matches!((a, b), (V::M(_), V::M(_)))
        {
            return self.compare_aggr(op, t, a, b);
        }
        match t.core() {
            Core::String | Core::UntypedString => {
                let (ap, bp) = (self.mem_of(a, TypeId::STRING), self.mem_of(b, TypeId::STRING));
                let (ad, al) = (self.load(Ty::Ptr, ap, 0), self.load(Ty::I64, ap, 8));
                let (bd, bl) = (self.load(Ty::Ptr, bp, 0), self.load(Ty::I64, bp, 8));
                let f = self.helper(Helper::StrCmp);
                let c = self.b.call_func(f, &[ad, al, bd, bl], Some(Ty::I64)).unwrap();
                let z = self.iconst(Ty::I64, 0);
                self.compare(op, TypeId::int(IntTy::Int), c, z)
            }
            Core::Slice | Core::DynArray | Core::Map | Core::SoaPointer => {
                // A slice, dynamic array or map is nil when its data pointer is (upstream
                // `lb_emit_comp_against_nil`; M5.5: dynamic arrays and maps were an internal
                // error).
                let m = mem_side(a, b);
                let d = self.load(Ty::Ptr, m, 0);
                let z = self.iconst(Ty::Ptr, 0);
                self.b.ins(InstKind::Icmp { cc: eq_cc, ty: Ty::Ptr, a: d, b: z }, Ty::I8)
            }
            Core::Any => {
                // Upstream: `a == nil` when the data pointer or the typeid is nil;
                // `a != nil` when both are not.
                let m = mem_side(a, b);
                let d = self.load(Ty::I64, m, 0);
                let id = self.load(Ty::I64, m, 8);
                let z = self.iconst(Ty::I64, 0);
                let x = self.b.ins(InstKind::Icmp { cc: eq_cc, ty: Ty::I64, a: d, b: z }, Ty::I8);
                let y = self.b.ins(InstKind::Icmp { cc: eq_cc, ty: Ty::I64, a: id, b: z }, Ty::I8);
                let op = if op == BinaryOp::Eq { BinOp::Or } else { BinOp::And };
                self.b.ins(InstKind::Bin { op, ty: Ty::I8, a: x, b: y }, Ty::I8)
            }
            Core::Union => {
                let m = mem_side(a, b);
                let tag = self.read_tag(t, m);
                let z = self.iconst(Ty::I64, 0);
                self.b.ins(InstKind::Icmp { cc: eq_cc, ty: Ty::I64, a: tag, b: z }, Ty::I8)
            }
            Core::BitSet if !matches!(op, BinaryOp::Eq | BinaryOp::NotEq) => {
                let (a, b) = (Self::scalar(a), Self::scalar(b));
                let ty = self.sty(t);
                // a <= b: a & ~b == 0 (strict: and a != b).
                let (x, y) = if matches!(op, BinaryOp::LtEq | BinaryOp::Lt) { (a, b) } else { (b, a) };
                let ny = self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: y }, ty);
                let r = self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: x, b: ny }, ty);
                let z = self.iconst(ty, 0);
                let sub = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty, a: r, b: z }, Ty::I8);
                if matches!(op, BinaryOp::Lt | BinaryOp::Gt) {
                    let ne = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a, b }, Ty::I8);
                    self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: sub, b: ne }, Ty::I8)
                } else {
                    sub
                }
            }
            _ => {
                let m = self.mt(t);
                // `f16` (M7): compared as `f32` (exact).
                if m.core() == Core::F16 {
                    let x = self.f16_call("f16_to_f32", Self::scalar(a));
                    let y = self.f16_call("f16_to_f32", Self::scalar(b));
                    return self.compare(op, TypeId::F32, x, y);
                }
                self.compare(op, m, Self::scalar(a), Self::scalar(b))
            }
        }
    }

    pub(super) fn compare(&mut self, op: BinaryOp, t: TypeId, a: ValueId, b: ValueId) -> ValueId {
        let ty = self.sty(t);
        if t.is_float() {
            let cc = match op {
                BinaryOp::Eq => FloatCC::Eq,
                BinaryOp::NotEq => FloatCC::Ne,
                BinaryOp::Lt => FloatCC::Lt,
                BinaryOp::LtEq => FloatCC::Le,
                BinaryOp::Gt => FloatCC::Gt,
                BinaryOp::GtEq => FloatCC::Ge,
                _ => unreachable!(),
            };
            return self.b.ins(InstKind::Fcmp { cc, ty, a, b }, Ty::I8);
        }
        // A boolean is true when its payload is non-zero: both operands are normalised
        // before `==`/`!=` (upstream dev-2026-12; M5.5:
        // tests/issues/test_issue_bool_comparison_truthiness, a transmuted `2` was neither
        // `true` nor `false`).
        let (a, b) = if t.is_boolean() {
            let (za, zb) = (self.iconst(ty, 0), self.iconst(ty, 0));
            (self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a, b: za }, Ty::I8), self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a: b, b: zb }, Ty::I8))
        } else {
            (a, b)
        };
        let ty = if t.is_boolean() { Ty::I8 } else { ty };
        let s = t.signed();
        let cc = match (op, s) {
            (BinaryOp::Eq, _) => IntCC::Eq,
            (BinaryOp::NotEq, _) => IntCC::Ne,
            (BinaryOp::Lt, true) => IntCC::Slt,
            (BinaryOp::Lt, false) => IntCC::Ult,
            (BinaryOp::LtEq, true) => IntCC::Sle,
            (BinaryOp::LtEq, false) => IntCC::Ule,
            (BinaryOp::Gt, true) => IntCC::Sgt,
            (BinaryOp::Gt, false) => IntCC::Ugt,
            (BinaryOp::GtEq, true) => IntCC::Sge,
            (BinaryOp::GtEq, false) => IntCC::Uge,
            _ => unreachable!(),
        };
        self.b.ins(InstKind::Icmp { cc, ty, a, b }, Ty::I8)
    }

    /// Arithmetic, including the bit_set operators (`|`, `&`, `~` as symmetric difference,
    /// `-` and `&~` as difference).
    pub(super) fn arith_any(&mut self, op: BinaryOp, t: TypeId, rt: TypeId, a: ValueId, b: ValueId) -> ValueId {
        if t.core() == Core::BitSet {
            let ty = self.sty(t);
            return match op {
                BinaryOp::Or | BinaryOp::Add => self.b.ins(InstKind::Bin { op: BinOp::Or, ty, a, b }, ty),
                BinaryOp::And => self.b.ins(InstKind::Bin { op: BinOp::And, ty, a, b }, ty),
                BinaryOp::Xor => self.b.ins(InstKind::Bin { op: BinOp::Xor, ty, a, b }, ty),
                _ => {
                    let nb = self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: b }, ty);
                    self.b.ins(InstKind::Bin { op: BinOp::And, ty, a, b: nb }, ty)
                }
            };
        }
        let m = self.mt(t);
        let rm = self.mt(rt);
        // `f16` (M7): in `f32`, each result rounded back (exact for + - * /).
        if m.core() == Core::F16 {
            let x = self.f16_call("f16_to_f32", a);
            let y = self.f16_call("f16_to_f32", b);
            let r = self.arith(op, TypeId::F32, TypeId::F32, x, y);
            return self.f16_call("f32_to_f16", r);
        }
        self.arith(op, m, rm, a, b)
    }

    /// Arithmetic on two already-evaluated operands of type `t` (shift amounts may differ).
    pub(super) fn arith(&mut self, op: BinaryOp, t: TypeId, _amount_ty: TypeId, a: ValueId, b: ValueId) -> ValueId {
        let ty = t.oir();
        let bin = |s: &mut Self, op: BinOp, a, b| s.b.ins(InstKind::Bin { op, ty, a, b }, ty);
        if t.is_float() {
            let fop = match op {
                BinaryOp::Add => BinOp::FAdd,
                BinaryOp::Sub => BinOp::FSub,
                BinaryOp::Mul => BinOp::FMul,
                BinaryOp::Quo => BinOp::FDiv,
                _ => unreachable!("checked float operator"),
            };
            return bin(self, fop, a, b);
        }
        let s = t.signed();
        match op {
            BinaryOp::Add => bin(self, BinOp::Add, a, b),
            BinaryOp::Sub => bin(self, BinOp::Sub, a, b),
            BinaryOp::Mul => bin(self, BinOp::Mul, a, b),
            BinaryOp::Quo => bin(self, if s { BinOp::SDiv } else { BinOp::UDiv }, a, b),
            BinaryOp::Mod => bin(self, if s { BinOp::SRem } else { BinOp::URem }, a, b),
            BinaryOp::ModMod if !s => bin(self, BinOp::URem, a, b),
            BinaryOp::ModMod => {
                // r = a % b; r + (b if r != 0 && sign(r) != sign(b) else 0)
                let r = bin(self, BinOp::SRem, a, b);
                let zero = self.iconst(ty, 0);
                let nz = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a: r, b: zero }, Ty::I8);
                let x = bin(self, BinOp::Xor, r, b);
                let neg = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty, a: x, b: zero }, Ty::I8);
                let c = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: nz, b: neg }, Ty::I8);
                let cw = if ty == Ty::I8 { c } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: ty, a: c }, ty) };
                let m = self.b.ins(InstKind::Un { op: UnOp::Neg, ty, a: cw }, ty);
                let adj = bin(self, BinOp::And, b, m);
                bin(self, BinOp::Add, r, adj)
            }
            BinaryOp::And => bin(self, BinOp::And, a, b),
            BinaryOp::Or => bin(self, BinOp::Or, a, b),
            BinaryOp::Xor => bin(self, BinOp::Xor, a, b),
            BinaryOp::AndNot => {
                let nb = if t.is_boolean() {
                    let one = self.iconst(Ty::I8, 1);
                    bin(self, BinOp::Xor, b, one)
                } else {
                    self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: b }, ty)
                };
                bin(self, BinOp::And, a, nb)
            }
            BinaryOp::Shl => bin(self, BinOp::Shl, a, b),
            BinaryOp::Shr => bin(self, if s { BinOp::AShr } else { BinOp::LShr }, a, b),
            _ => unreachable!("not an arithmetic operator"),
        }
    }

    pub(super) fn convert(&mut self, from: TypeId, to: TypeId, v: ValueId) -> ValueId {
        let (ft, tt) = (from.oir(), to.oir());
        let cast = |s: &mut Self, op: CastOp| s.b.ins(InstKind::Cast { op, from: ft, to: tt, a: v }, tt);
        match (from.is_float(), to.is_float()) {
            (true, true) => match (ft, tt) {
                (Ty::F32, Ty::F64) => cast(self, CastOp::FPromote),
                (Ty::F64, Ty::F32) => cast(self, CastOp::FDemote),
                _ => v,
            },
            (false, true) => cast(self, if from.signed() { CastOp::SIntToF } else { CastOp::UIntToF }),
            (true, false) => cast(self, if to.signed() { CastOp::FToSInt } else { CastOp::FToUInt }),
            // Upstream `lb_emit_conv`: a boolean converts to an integer or another boolean as
            // `v != 0`, and an integer to a boolean likewise (M5: `bool(256)` is true).
            (false, false) if (from.is_boolean() || to.is_boolean()) && from != to => {
                let z = self.iconst(ft, 0);
                let ne = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: ft, a: v, b: z }, Ty::I8);
                if tt == Ty::I8 { ne } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: tt, a: ne }, tt) }
            }
            (false, false) => {
                if ft.bits() == tt.bits() {
                    v
                } else if ft.bits() > tt.bits() {
                    cast(self, CastOp::Trunc)
                } else if from.signed() {
                    cast(self, CastOp::Sext)
                } else {
                    // Unsigned integers and booleans (0 or 1) zero-extend.
                    cast(self, CastOp::Zext)
                }
            }
        }
    }
}
