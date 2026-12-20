//! Lowering of `bit_field` fields (M7, `check::Selection::BitField`): the value of field
//! `index` is its `bits` bits starting at bit `offset` of the backing value, where bit `k` is
//! bit `k % 8` of byte `k / 8` in memory (upstream `lb_copy_bits`). A read masks an unsigned
//! or boolean field and sign-extends a signed one (`(r ~ m) - m`, upstream `lb_addr_load`);
//! a write changes only the field's bits.
//!
//! A backing integer of 1, 2, 4 or 8 bytes is read and written as one word (the target is
//! little-endian and big-endian backings are refused by the checker); any other backing
//! (an array, a 128-bit integer) byte by byte over the bytes the field spans.

use super::*;
use crate::types::BitFieldMember;

impl<'a> Lower<'a> {
    fn bit_field_member(&self, bt: TypeId, index: u32) -> (TypeId, BitFieldMember) {
        match self.base_kind(bt) {
            Some(TypeKind::BitField(bf)) => (bf.backing, bf.fields[index as usize].clone()),
            _ => unreachable!("checked: a bit_field"),
        }
    }

    /// The backing's word type when it is read and written whole.
    fn bit_field_word(&mut self, backing: TypeId) -> Option<Ty> {
        if !matches!(backing.core(), Core::Int(_) | Core::EndianInt(..)) {
            return None;
        }
        match self.size(backing) {
            1 => Some(Ty::I8),
            2 => Some(Ty::I16),
            4 => Some(Ty::I32),
            8 => Some(Ty::I64),
            _ => None,
        }
    }

    fn widen64(&mut self, v: ValueId, from: Ty) -> ValueId {
        if from == Ty::I64 { v } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from, to: Ty::I64, a: v }, Ty::I64) }
    }

    fn narrow64(&mut self, v: ValueId, to: Ty) -> ValueId {
        if to == Ty::I64 { v } else { self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to, a: v }, to) }
    }

    /// Field `index` of the `bit_field` of type `bt` at `base`.
    pub(super) fn bit_field_load(&mut self, base: ValueId, bt: TypeId, index: u32) -> V {
        let (backing, m) = self.bit_field_member(bt, index);
        let (o, s) = (m.offset, u32::from(m.bits));
        let raw = match self.bit_field_word(backing) {
            Some(w) => {
                let x = self.load(w, base, 0);
                let x = self.widen64(x, w);
                let sh = self.iconst(Ty::I64, u64::from(o));
                self.bin64(BinOp::LShr, x, sh)
            }
            None => {
                let mut acc = self.iconst(Ty::I64, 0);
                for byte in o / 8..=(o + s - 1) / 8 {
                    let x = self.load(Ty::I8, base, byte);
                    let x = self.widen64(x, Ty::I8);
                    let at = 8 * byte;
                    let part = if at >= o {
                        let sh = self.iconst(Ty::I64, u64::from(at - o));
                        self.bin64(BinOp::Shl, x, sh)
                    } else {
                        let sh = self.iconst(Ty::I64, u64::from(o - at));
                        self.bin64(BinOp::LShr, x, sh)
                    };
                    acc = self.bin64(BinOp::Or, acc, part);
                }
                acc
            }
        };
        let mut r = raw;
        if s < 64 {
            let mask = self.iconst(Ty::I64, (1u64 << s) - 1);
            r = self.bin64(BinOp::And, r, mask);
        }
        let it = if m.ty.core() == Core::Enum {
            match self.base_kind(m.ty) {
                Some(TypeKind::Enum(en)) => en.base,
                _ => m.ty,
            }
        } else {
            m.ty
        };
        if !m.ty.is_boolean() && it.native().signed() {
            let sign = self.iconst(Ty::I64, 1u64 << (s - 1));
            let x = self.bin64(BinOp::Xor, r, sign);
            r = self.bin64(BinOp::Sub, x, sign);
        }
        let ty = self.sty(m.ty);
        V::S(self.narrow64(r, ty))
    }

    /// Store `v` into field `index` of the `bit_field` of type `bt` at `base`.
    pub(super) fn bit_field_store(&mut self, base: ValueId, bt: TypeId, index: u32, v: V) {
        let (backing, m) = self.bit_field_member(bt, index);
        let (o, s) = (m.offset, u32::from(m.bits));
        let ty = self.sty(m.ty);
        let x = Self::scalar(v);
        let x = self.widen64(x, ty);
        let x = if s < 64 {
            let mask = self.iconst(Ty::I64, (1u64 << s) - 1);
            self.bin64(BinOp::And, x, mask)
        } else {
            x
        };
        match self.bit_field_word(backing) {
            Some(w) => {
                // `o + s` is at most 64 here.
                let field_mask: u128 = ((1u128 << s) - 1) << o;
                let old = self.load(w, base, 0);
                let old = self.widen64(old, w);
                let keep = self.iconst(Ty::I64, !(field_mask as u64));
                let old = self.bin64(BinOp::And, old, keep);
                let sh = self.iconst(Ty::I64, u64::from(o));
                let part = self.bin64(BinOp::Shl, x, sh);
                let new = self.bin64(BinOp::Or, old, part);
                let new = self.narrow64(new, w);
                self.store_at(w, base, 0, new);
            }
            None => {
                for byte in o / 8..=(o + s - 1) / 8 {
                    let at = 8 * byte;
                    let bmask = (0..8u32).filter(|k| (o..o + s).contains(&(at + k))).fold(0u64, |m, k| m | 1 << k);
                    let part = if at >= o {
                        let sh = self.iconst(Ty::I64, u64::from(at - o));
                        self.bin64(BinOp::LShr, x, sh)
                    } else {
                        let sh = self.iconst(Ty::I64, u64::from(o - at));
                        self.bin64(BinOp::Shl, x, sh)
                    };
                    let pm = self.iconst(Ty::I64, bmask);
                    let part = self.bin64(BinOp::And, part, pm);
                    let old = self.load(Ty::I8, base, byte);
                    let old = self.widen64(old, Ty::I8);
                    let km = self.iconst(Ty::I64, !bmask & 0xFF);
                    let old = self.bin64(BinOp::And, old, km);
                    let new = self.bin64(BinOp::Or, old, part);
                    let new = self.narrow64(new, Ty::I8);
                    self.store_at(Ty::I8, base, byte, new);
                }
            }
        }
    }
}
