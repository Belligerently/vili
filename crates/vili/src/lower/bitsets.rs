//! bit_sets held in memory (M5: more than 64 bits; M7.5: backed by an array of integers,
//! `bit_set[E; [4]u64]`, upstream tests/internal/test_bit_set_array). Bit `k` (a member's
//! value less the lower bound) is bit `k % 8` of byte `k / 8`, as in an integer on this
//! little-endian target, so these sets are operated on a word at a time: 8 bytes, or the
//! largest power of two that divides the set's size. Before M7.5 only copies, transmutes and
//! `for in` were lowered for them.

use super::*;
use crate::bignum::BigInt;

impl<'a> Lower<'a> {
    /// The word type, its size in bytes, and the number of words of the set type `t`.
    fn wbs_words(&mut self, t: TypeId) -> (Ty, u32, u32) {
        let size = self.size(t);
        let w = [8u32, 4, 2, 1].into_iter().find(|w| size.is_multiple_of(*w)).expect("a size");
        let ty = match w {
            8 => Ty::I64,
            4 => Ty::I32,
            2 => Ty::I16,
            _ => Ty::I8,
        };
        (ty, w, size / w)
    }

    fn word_i64(&mut self, ty: Ty, v: ValueId) -> ValueId {
        if ty == Ty::I64 { v } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: ty, to: Ty::I64, a: v }, Ty::I64) }
    }

    /// A constant set: its bits, word by word, in a fresh temporary.
    pub(super) fn wbs_const(&mut self, t: TypeId, v: &BigInt) -> V {
        let (ty, w, n) = self.wbs_words(t);
        let bytes = v.le_bytes((w * n) as usize);
        let s = self.temp(t);
        let p = self.slot_addr(s);
        for i in 0..n {
            let word = (0..w).fold(0u64, |acc, j| acc | (bytes[(i * w + j) as usize] as u64) << (8 * j));
            let c = self.iconst(ty, word);
            self.store_at(ty, p, i * w, c);
        }
        V::M(p)
    }

    /// The address of the word holding bit `k` (an `I64` within the set's size) of the set at
    /// `p`, and `k` within that word (an `I64`).
    fn wbs_bit_at(&mut self, t: TypeId, p: ValueId, k: ValueId) -> (ValueId, ValueId) {
        let (_, w, _) = self.wbs_words(t);
        let shift = (8 * w).trailing_zeros() as u64;
        let sh = self.iconst(Ty::I64, shift);
        let idx = self.b.ins(InstKind::Bin { op: BinOp::LShr, ty: Ty::I64, a: k, b: sh }, Ty::I64);
        let a = self.b.ins(InstKind::PtrAdd { ptr: p, idx: Some(idx), scale: w, off: 0 }, Ty::Ptr);
        let m = self.iconst(Ty::I64, (8 * w - 1) as u64);
        let bit = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: k, b: m }, Ty::I64);
        (a, bit)
    }

    /// `T{e, ...}`: zero, then each member's bit set; the members are evaluated in order.
    pub(super) fn wbs_literal(&mut self, t: TypeId, elem: TypeId, lo: i64, elems: &[&'a Expr]) -> V {
        let (ty, _, _) = self.wbs_words(t);
        let s = self.temp(t);
        let p = self.slot_addr(s);
        let size = self.size(t);
        self.memzero(p, size);
        for el in elems {
            let v = self.expr(el);
            let v = self.widen_i64(elem, v);
            let lov = self.iconst(Ty::I64, lo as u64);
            let k = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: v, b: lov }, Ty::I64);
            let p = self.slot_addr(s);
            let (a, bit) = self.wbs_bit_at(t, p, k);
            let one = self.iconst(Ty::I64, 1);
            let m = self.b.ins(InstKind::Bin { op: BinOp::Shl, ty: Ty::I64, a: one, b: bit }, Ty::I64);
            let m = if ty == Ty::I64 { m } else { self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: ty, a: m }, ty) };
            let cur = self.load(ty, a, 0);
            let nv = self.b.ins(InstKind::Bin { op: BinOp::Or, ty, a: cur, b: m }, ty);
            self.store_at(ty, a, 0, nv);
        }
        V::M(self.slot_addr(s))
    }

    /// `x in s` for the set at `p`: the stored bit at index `x - lower`, as upstream, also
    /// outside the declared range (M7.5 audit); false beyond the set's storage (the word
    /// read is then the first, without branching).
    pub(super) fn wbs_has(&mut self, st: TypeId, p: ValueId, xt: TypeId, x: ValueId) -> ValueId {
        let Some(TypeKind::BitSet { lo, .. }) = self.base_kind(st) else { unreachable!() };
        let (ty, _, _) = self.wbs_words(st);
        let bits = u64::from(self.size(st)) * 8;
        let xv = self.widen_i64(xt, x);
        let lov = self.iconst(Ty::I64, lo as u64);
        let k = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: xv, b: lov }, Ty::I64);
        let span = self.iconst(Ty::I64, bits - 1);
        let inr = self.b.ins(InstKind::Icmp { cc: IntCC::Ule, ty: Ty::I64, a: k, b: span }, Ty::I8);
        let in64 = self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: inr }, Ty::I64);
        let z = self.iconst(Ty::I64, 0);
        let keep = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: z, b: in64 }, Ty::I64);
        let k = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: k, b: keep }, Ty::I64);
        let (a, bit) = self.wbs_bit_at(st, p, k);
        let word = self.load(ty, a, 0);
        let word = self.word_i64(ty, word);
        let sh = self.b.ins(InstKind::Bin { op: BinOp::LShr, ty: Ty::I64, a: word, b: bit }, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let b = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: sh, b: one }, Ty::I64);
        let b8 = self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: Ty::I8, a: b }, Ty::I8);
        self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: b8, b: inr }, Ty::I8)
    }

    /// `| + & ~ - &~` on two sets, word by word.
    pub(super) fn wbs_arith(&mut self, op: BinaryOp, t: TypeId, a: V, b: V) -> V {
        let (ty, w, n) = self.wbs_words(t);
        let (pa, pb) = (self.mem_of(a, t), self.mem_of(b, t));
        let s = self.temp(t);
        let d = self.slot_addr(s);
        for i in 0..n {
            let (x, y) = (self.load(ty, pa, i * w), self.load(ty, pb, i * w));
            let r = match op {
                BinaryOp::Or | BinaryOp::Add => self.b.ins(InstKind::Bin { op: BinOp::Or, ty, a: x, b: y }, ty),
                BinaryOp::And => self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: x, b: y }, ty),
                BinaryOp::Xor => self.b.ins(InstKind::Bin { op: BinOp::Xor, ty, a: x, b: y }, ty),
                _ => {
                    let ny = self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: y }, ty);
                    self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: x, b: ny }, ty)
                }
            };
            self.store_at(ty, d, i * w, r);
        }
        V::M(d)
    }

    /// `~s`: the members of the set that `s` lacks (upstream `mask &~ s`,
    /// `TypeTable::bit_set_mask`).
    pub(super) fn wbs_not(&mut self, t: TypeId, a: V) -> V {
        let (ty, w, n) = self.wbs_words(t);
        let mask = self.tt.bit_set_mask(t, 8 * (w * n) as u64).le_bytes((w * n) as usize);
        let pa = self.mem_of(a, t);
        let s = self.temp(t);
        let d = self.slot_addr(s);
        for i in 0..n {
            let mw = (0..w).fold(0u64, |acc, j| acc | (mask[(i * w + j) as usize] as u64) << (8 * j));
            let x = self.load(ty, pa, i * w);
            let nx = self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: x }, ty);
            let m = self.iconst(ty, mw);
            let r = self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: nx, b: m }, ty);
            self.store_at(ty, d, i * w, r);
        }
        V::M(d)
    }

    /// `== != < <= > >=` on two sets: equality, and (strict) subset or superset.
    pub(super) fn wbs_compare(&mut self, op: BinaryOp, t: TypeId, a: V, b: V) -> ValueId {
        let (ty, w, n) = self.wbs_words(t);
        let (pa, pb) = (self.mem_of(a, t), self.mem_of(b, t));
        let (pa, pb) = if matches!(op, BinaryOp::Gt | BinaryOp::GtEq) { (pb, pa) } else { (pa, pb) };
        let mut diff = self.zero(ty);
        let mut extra = self.zero(ty);
        for i in 0..n {
            let (x, y) = (self.load(ty, pa, i * w), self.load(ty, pb, i * w));
            let d = self.b.ins(InstKind::Bin { op: BinOp::Xor, ty, a: x, b: y }, ty);
            diff = self.b.ins(InstKind::Bin { op: BinOp::Or, ty, a: diff, b: d }, ty);
            let ny = self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: y }, ty);
            let e = self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: x, b: ny }, ty);
            extra = self.b.ins(InstKind::Bin { op: BinOp::Or, ty, a: extra, b: e }, ty);
        }
        let z = self.zero(ty);
        let ne = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a: diff, b: z }, Ty::I8);
        let sub = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty, a: extra, b: z }, Ty::I8);
        match op {
            BinaryOp::Eq => self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty, a: diff, b: z }, Ty::I8),
            BinaryOp::NotEq => ne,
            BinaryOp::LtEq | BinaryOp::GtEq => sub,
            _ => self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: sub, b: ne }, Ty::I8),
        }
    }

    /// `card(s)`: the population count of every word.
    pub(super) fn wbs_card(&mut self, t: TypeId, a: V) -> ValueId {
        let (ty, w, n) = self.wbs_words(t);
        let pa = self.mem_of(a, t);
        let mut sum = self.iconst(Ty::I64, 0);
        for i in 0..n {
            let x = self.load(ty, pa, i * w);
            let x = self.word_i64(ty, x);
            let c = self.popcount(x);
            sum = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: sum, b: c }, Ty::I64);
        }
        sum
    }

    /// `for e in s` over a set of other than 16 bytes (the two-word walk of
    /// `for_in_bit_set` covers those): a copy of the set is read once, and each bit of the
    /// range tested in order.
    pub(super) fn for_in_wide_bit_set(&mut self, label: Option<Name>, names: &'a [Name], x: &'a Expr, body: Block) {
        let t = self.ty(x);
        let Some(TypeKind::BitSet { elem, lo, hi, .. }) = self.base_kind(t) else { unreachable!("checked bit_set") };
        let v = self.val(x);
        let src = self.mem_of(v, t);
        let s = self.temp(t);
        let d = self.slot_addr(s);
        let size = self.size(t);
        self.copy(d, src, size);
        let z = self.iconst(Ty::I64, 0);
        let kl = self.local_of(z);
        let (head, test, body_b, next, done) = (self.b.new_block(), self.b.new_block(), self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.jump(head);
        self.b.switch_to(head);
        let k = self.local_get(kl, Ty::I64);
        let span = self.iconst(Ty::I64, (hi - lo) as u64);
        let c = self.b.ins(InstKind::Icmp { cc: IntCC::Ule, ty: Ty::I64, a: k, b: span }, Ty::I8);
        self.b.terminate(Term::Br { cond: c, then_: test, else_: done });
        self.b.switch_to(test);
        let (ty, _, _) = self.wbs_words(t);
        let k = self.local_get(kl, Ty::I64);
        let p = self.slot_addr(s);
        let (a, bit) = self.wbs_bit_at(t, p, k);
        let word = self.load(ty, a, 0);
        let word = self.word_i64(ty, word);
        let sh = self.b.ins(InstKind::Bin { op: BinOp::LShr, ty: Ty::I64, a: word, b: bit }, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let b = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: sh, b: one }, Ty::I64);
        let z = self.iconst(Ty::I64, 0);
        let set = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::I64, a: b, b: z }, Ty::I8);
        self.b.terminate(Term::Br { cond: set, then_: body_b, else_: next });
        self.b.switch_to(body_b);
        self.defers.push(Vec::new());
        if let Some(n0) = names.first()
            && let Some((var, _)) = self.sym_var(n0)
        {
            let k = self.local_get(kl, Ty::I64);
            let lov = self.iconst(Ty::I64, lo as u64);
            let val = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: k, b: lov }, Ty::I64);
            let em = self.mt(elem);
            let ev = self.convert(TypeId::int(IntTy::Int), em, val);
            self.store_place(Place::Var(var), elem, V::S(ev));
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(next), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(next);
        self.b.switch_to(next);
        let k = self.local_get(kl, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let k1 = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: k, b: one }, Ty::I64);
        self.b.ins_void(InstKind::LocalSet(kl, k1));
        self.jump(head);
        self.b.switch_to(done);
    }
}
