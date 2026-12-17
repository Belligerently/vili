//! Conversions involving `f16`, endian-specific, complex and quaternion types (M5).
//!
//! Representations (see `TypeId::oir`):
//! - `f16` is its binary16 bit pattern (an `I16`). Vili's backends have no half-precision
//!   arithmetic, so conversions call the runtime's own helpers (`f16_to_f32`, `f32_to_f16`,
//!   `f64_to_f16` in `base:runtime/internal.odin`, the procedures behind the compiler-rt
//!   entry points LLVM calls for the same conversions). Every `f16` is exactly an `f32`,
//!   and integers convert through `f64` (exact below 2^53; anything larger is beyond the
//!   `f16` range either way), so each conversion rounds once.
//! - An endian-specific value holds its stored bytes: little-endian types are the
//!   platform's own; a big-endian value is the byte-swapped integer, or the byte-swapped
//!   bits of the float.
//! - Complex and quaternion values are memory values: 2 or 4 float components, in upstream's
//!   order (`real, imag` and `imag, jmag, kmag, real`, see [`component_offset`]).

use super::*;
use crate::types::Endian;

/// The number of components and the component type of a complex or quaternion type.
pub(super) fn components(t: TypeId) -> (u32, TypeId) {
    let (bits, n) = match t.core() {
        Core::Complex(b) => (b as u32 / 2, 2),
        Core::Quaternion(b) => (b as u32 / 4, 4),
        c => unreachable!("{c:?} has no components"),
    };
    let e = match bits {
        16 => TypeId::F16,
        32 => TypeId::F32,
        _ => TypeId::F64,
    };
    (n, e)
}

/// Byte offset of component `k` (0 = real, 1 = i, 2 = j, 3 = k). Upstream stores a
/// quaternion as `{imag, jmag, kmag, real}` (`lb_emit_conv`, `type_info` of quaternions:
/// "x, y, z, w" with `w` the real part); a complex number as `{real, imag}`.
pub(super) fn component_offset(t: TypeId, k: u32) -> u32 {
    let (_, e) = components(t);
    let es = match e.core() {
        Core::F16 => 2,
        Core::F32 => 4,
        _ => 8,
    };
    let slot = match t.core() {
        Core::Quaternion(_) => (k + 3) % 4,
        _ => k,
    };
    slot * es
}

impl<'a> Lower<'a> {
    /// The bits of `v` (of type `from`) as a value of type `to`, of the same width.
    pub(super) fn bits_as(&mut self, from: Ty, to: Ty, v: ValueId) -> ValueId {
        if from == to {
            return v;
        }
        let s = self.raw_temp(from.bytes(), from.bytes());
        let a = self.slot_addr(s);
        self.store_at(from, a, 0, v);
        self.load(to, a, 0)
    }

    fn bswap(&mut self, ty: Ty, v: ValueId) -> ValueId {
        self.b.ins(InstKind::Un { op: UnOp::Bswap, ty, a: v }, ty)
    }

    /// A 128-bit value with its 16 bytes reversed.
    pub(super) fn bswap_wide(&mut self, v: V) -> V {
        let (lo, hi) = self.halves(v);
        let (nlo, nhi) = (self.bswap(Ty::I64, hi), self.bswap(Ty::I64, lo));
        self.wide(nlo, nhi)
    }

    /// An endian-specific value as its platform-order type ([`TypeId::native`]).
    /// `a op b` of an endian-specific type (M5): both operands in the native type, the
    /// result back in the type's byte order.
    pub(super) fn endian_arith(&mut self, op: BinaryOp, t: TypeId, a: V, b: V) -> V {
        let n = t.native();
        let (a, b) = (self.endian_to_native(t, a), self.endian_to_native(t, b));
        let r = self.arith_any(op, n, n, Self::scalar(a), Self::scalar(b));
        self.native_to_endian(t, V::S(r))
    }

    /// `a << b` / `a >> b` where the operand type `t` or the amount type `rt` is
    /// endian-specific: shifted in the native types, the result back in `t`'s order (M5.5).
    pub(super) fn endian_shift(&mut self, op: BinaryOp, t: TypeId, rt: TypeId, a: V, b: V) -> V {
        let (n, rn) = (t.native(), rt.native());
        let (a, b) = (self.endian_to_native(t, a), self.endian_to_native(rt, b));
        let r = if is_wide(n) {
            self.wide_arith(op, n, rn, a, b)
        } else if is_wide(rn) {
            let k = self.shift_amount(rn, b);
            V::S(self.arith_any(op, n, TypeId::int(IntTy::Uint), Self::scalar(a), k))
        } else {
            V::S(self.arith_any(op, n, rn, Self::scalar(a), Self::scalar(b)))
        };
        self.native_to_endian(t, r)
    }

    pub(super) fn endian_to_native(&mut self, t: TypeId, v: V) -> V {
        match t.core() {
            Core::EndianInt(_, Endian::Little) | Core::EndianFloat(_, Endian::Little) => v,
            Core::EndianInt(i, Endian::Big) if i.is_wide() => self.bswap_wide(v),
            Core::EndianInt(_, Endian::Big) | Core::EndianFloat(16, Endian::Big) => {
                let ty = t.oir();
                V::S(self.bswap(ty, Self::scalar(v)))
            }
            Core::EndianFloat(_, Endian::Big) => {
                let it = t.oir();
                let sw = self.bswap(it, Self::scalar(v));
                let ft = t.native().oir();
                V::S(self.bits_as(it, ft, sw))
            }
            _ => v,
        }
    }

    /// The inverse of [`Self::endian_to_native`].
    pub(super) fn native_to_endian(&mut self, t: TypeId, v: V) -> V {
        match t.core() {
            Core::EndianInt(_, Endian::Little) | Core::EndianFloat(_, Endian::Little) => v,
            Core::EndianInt(i, Endian::Big) if i.is_wide() => self.bswap_wide(v),
            Core::EndianInt(_, Endian::Big) | Core::EndianFloat(16, Endian::Big) => {
                let ty = t.oir();
                V::S(self.bswap(ty, Self::scalar(v)))
            }
            Core::EndianFloat(_, Endian::Big) => {
                let ft = t.native().oir();
                let it = t.oir();
                let bits = self.bits_as(ft, it, Self::scalar(v));
                V::S(self.bswap(it, bits))
            }
            _ => v,
        }
    }

    fn f16_call(&mut self, name: &str, v: ValueId) -> ValueId {
        let r = self.runtime_call(name, vec![V::S(v)]);
        Self::scalar(r.into_iter().next().expect("one result").0)
    }

    /// A numeric conversion where `from` or `to` is `f16`, endian-specific, complex or a
    /// quaternion (both are machine types, see `mt`).
    pub(super) fn ext_convert(&mut self, from: TypeId, to: TypeId, v: V) -> V {
        if from == to {
            return v;
        }
        if from.is_endian() {
            let v = self.endian_to_native(from, v);
            return self.ext_convert(from.native(), to, v);
        }
        if to.is_endian() {
            let r = self.ext_convert(from, to.native(), v);
            return self.native_to_endian(to, r);
        }
        if to.is_complex_like() {
            let (n, et) = components(to);
            let s = self.temp(to);
            let dst = self.slot_addr(s);
            let size = self.size(to);
            self.memzero(dst, size);
            let src_n = if from.is_complex_like() { components(from).0 } else { 1 };
            for k in 0..n.min(src_n) {
                let (c, ft) = if from.is_complex_like() {
                    let (_, fe) = components(from);
                    let V::M(p) = v else { unreachable!("complex values are memory values") };
                    let off = component_offset(from, k);
                    (V::S(self.load(fe.oir(), p, off)), fe)
                } else {
                    (v, from)
                };
                let c = self.ext_convert(ft, et, c);
                let dst = self.slot_addr(s);
                self.store_at(et.oir(), dst, component_offset(to, k), Self::scalar(c));
            }
            return V::M(self.slot_addr(s));
        }
        if from.core() == Core::F16 {
            let x = self.f16_call("f16_to_f32", Self::scalar(v));
            return self.ext_convert(TypeId::F32, to, V::S(x));
        }
        if to.core() == Core::F16 {
            let x = Self::scalar(v);
            return V::S(match from.core() {
                Core::F32 => self.f16_call("f32_to_f16", x),
                _ => {
                    let d = self.convert(from, TypeId::F64, x);
                    self.f16_call("f64_to_f16", d)
                }
            });
        }
        if super::wide::is_wide(from) || super::wide::is_wide(to) {
            return self.wide_convert(from, to, v);
        }
        V::S(self.convert(from, to, Self::scalar(v)))
    }

    /// `real`, `imag`, `jmag`, `kmag` of a complex or quaternion value.
    pub(super) fn component(&mut self, t: TypeId, v: V, k: u32) -> V {
        let (_, e) = components(t);
        let V::M(p) = v else { unreachable!("complex values are memory values") };
        let off = component_offset(t, k);
        V::S(self.load(e.oir(), p, off))
    }
}
