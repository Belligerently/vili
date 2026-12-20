//! Argument and result lowering for darwin arm64: the one place that decides how a
//! source-level signature becomes an OIR machine signature (M3B-H). Both backends and the
//! interpreter only ever see the scalar result of this lowering.
//!
//! Rules (AAPCS64 with Apple's deviations; docs/ABI.md has the full description and the
//! evidence):
//! * scalars go in the next register of their class, then on the stack at their natural
//!   size and alignment (Apple packs stack arguments);
//! * a homogeneous floating-point aggregate (HFA: 1..=4 members of one float type, no
//!   padding) goes in consecutive SIMD registers, or entirely on the stack;
//! * another aggregate of at most 16 bytes goes in one or two consecutive general
//!   registers (Darwin: no even-pair rounding, even at alignment 16), or entirely on the
//!   stack (16-byte aligned there if its alignment is 16);
//! * a larger aggregate is passed by address; results larger than 16 bytes are returned
//!   through the address in x8.
//!
//! "Entirely on the stack" is expressed with filler parameters: when an aggregate's parts
//! do not fit in the remaining registers, fillers consume those registers (AAPCS64 C.11 and
//! C.13 set NGRN/NSRN to 8), so the backends' plain scalar assignment puts the parts on the
//! stack. Fillers carry no value (callers pass zero, callees ignore them).
//!
//! The two conventions differ where the official compiler differs from clang:
//! * `Mode::C` follows clang: an aggregate of at most 8 bytes is one 64-bit part (8 stack
//!   bytes);
//! * `Mode::Odin` follows the official compiler (`lbAbiArm64::compute_arg_types`): it is an
//!   integer of the aggregate's size, so a 1..=4-byte aggregate occupies 1, 2 or 4 stack
//!   bytes. In registers the two agree.
//! * The Odin convention also returns several results as one tuple (in registers when the
//!   tuple would be, otherwise all but the last through trailing out-pointers), passes
//!   large aggregates by address without a defensive copy (parameters are immutable), and
//!   appends the `context` pointer as the last parameter.

use crate::types::{Core, TypeId, TypeKind, TypeTable};
use oir::{AbiParam, CallConv, Ext, Sig, Ty};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    C,
    Odin,
}

/// One register-sized part of an aggregate: loaded from (or stored to) offset `off` with
/// type `ty`. Integer parts are always `I64` in `Mode::C`; the frontend reads aggregates
/// whose size is not a multiple of the part size through a padded temporary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub ty: Ty,
    pub off: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pass {
    /// Zero-sized: nothing is passed.
    Ignore,
    /// A scalar value in one parameter.
    Scalar(AbiParam),
    /// An aggregate split into consecutive parameters.
    Parts(Vec<Part>),
    /// The address of the value (C: of a caller-made copy).
    Indirect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetPass {
    Void,
    Scalar(AbiParam),
    /// In registers: `Sig::ret` and `Sig::rets`, in order.
    Parts(Vec<Part>),
    /// Through the address passed in x8 (OIR parameter 0).
    Sret,
}

/// How a procedure's results come back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Results {
    /// Zero or one result.
    Single(RetPass),
    /// Several results laid out as a tuple (struct) of type `tuple`, returned like a single
    /// value of that type.
    Tuple { tuple: TypeId, offsets: Vec<u32>, ret: RetPass },
    /// Several results: all but the last through out-pointer parameters `out[i]`, the last
    /// as a single value.
    Split { out: Vec<u32>, last: RetPass },
}

#[derive(Clone, Debug)]
pub struct Lowered {
    pub sig: Sig,
    /// Each source parameter's passing and the OIR index of its first parameter.
    pub params: Vec<(Pass, u32)>,
    pub results: Results,
    /// OIR index of the `context` parameter (Odin convention).
    pub ctx: Option<u32>,
}

/// The homogeneous floating-point aggregate classification of `t`: element type and member
/// count (any count; callers check `<= 4`).
pub fn hfa(tt: &mut TypeTable, t: TypeId) -> Option<(Ty, u32)> {
    match t.core() {
        Core::F32 => return Some((Ty::F32, 1)),
        Core::F64 => return Some((Ty::F64, 1)),
        // `complex64` is `struct {re, im: f32}` in the C ABI, a quaternion four floats.
        Core::Complex(64) => return Some((Ty::F32, 2)),
        Core::Complex(128) => return Some((Ty::F64, 2)),
        Core::Quaternion(128) => return Some((Ty::F32, 4)),
        Core::Quaternion(256) => return Some((Ty::F64, 4)),
        Core::Array | Core::EnumArray | Core::Struct => {}
        _ => return None,
    }
    let b = tt.base(t)?;
    match tt.kind(b).clone() {
        // An enumerated array is an LLVM array too (M5).
        TypeKind::Array { len, elem } | TypeKind::EnumArray { len, elem, .. } => {
            if len == 0 {
                return None;
            }
            let (e, n) = hfa(tt, elem)?;
            Some((e, n.checked_mul(u32::try_from(len).ok()?)?))
        }
        TypeKind::Struct(s) => {
            let mut found: Option<(Ty, u32)> = None;
            for f in s.fields.iter() {
                if f.ty.core() == Core::Struct && tt.size_of(f.ty).ok()? == 0 {
                    continue; // an empty struct occupies nothing
                }
                let (e, n) = hfa(tt, f.ty)?;
                found = match found {
                    None => Some((e, n)),
                    Some((fe, _)) if fe != e => return None,
                    Some((fe, total)) => Some((fe, if s.raw_union { total.max(n) } else { total + n })),
                };
            }
            let (e, n) = found?;
            // No padding.
            (tt.size_of(b).ok()? == e.bytes() as u64 * n as u64).then_some((e, n))
        }
        _ => None,
    }
}

/// The homogeneous short-vector aggregate classification of `t` in the C convention
/// (M7.5, AAPCS64 §5.9.5 and upstream `lbAbiArm64::is_homogenous_aggregate`): a `#simd`
/// vector of 8 or 16 bytes, or an array or struct (without padding) whose members are
/// all the same such vector. Returns the part type (`F64` holds an 8-byte vector's bits
/// in a d register, `V128` a 16-byte one in a q register), its size and the member count.
/// Upstream compares the LLVM vector types, so vectors with different lanes are not
/// homogeneous; Vili requires identical `#simd` types.
pub fn hva(tt: &mut TypeTable, t: TypeId) -> Option<(Ty, u32, u32)> {
    fn rec(tt: &mut TypeTable, t: TypeId, key: &mut Option<TypeId>) -> Option<u32> {
        let b = tt.base(t)?;
        match tt.kind(b).clone() {
            TypeKind::Simd { .. } => {
                let size = tt.size_of(b).ok()?;
                if size != 8 && size != 16 {
                    return None;
                }
                match *key {
                    None => *key = Some(b),
                    Some(k) if tt.identical(k, b) => {}
                    Some(_) => return None,
                }
                Some(1)
            }
            TypeKind::Array { len, elem } | TypeKind::EnumArray { len, elem, .. } => {
                if len == 0 {
                    return None;
                }
                rec(tt, elem, key)?.checked_mul(u32::try_from(len).ok()?)
            }
            TypeKind::Struct(s) if !s.raw_union && s.soa.is_none() => {
                let mut n = 0u32;
                for f in s.fields.iter() {
                    n += rec(tt, f.ty, key)?;
                }
                (n > 0).then_some(n)
            }
            _ => None,
        }
    }
    if !matches!(t.core(), Core::Simd | Core::Array | Core::EnumArray | Core::Struct) {
        return None;
    }
    let mut key = None;
    let n = rec(tt, t, &mut key)?;
    let vsize = tt.size_of(key?).ok()? as u32;
    // No padding.
    if tt.size_of(t).ok()? != vsize as u64 * n as u64 {
        return None;
    }
    Some((if vsize == 16 { Ty::V128 } else { Ty::F64 }, vsize, n))
}

/// Is `t` passed as an aggregate (not a single scalar register value)?
pub fn is_aggregate(t: TypeId) -> bool {
    // `#simd` vectors are memory aggregates in Vili (M4): Odin-convention procedures pass
    // them like arrays (Vili-internal); the C convention passes vectors of 8 or 16 bytes
    // in SIMD registers (M7.5, `hva`).
    matches!(
        t.core(),
        Core::String
            | Core::Array
            | Core::Slice
            | Core::Struct
            | Core::Union
            | Core::Any
            | Core::String16
            | Core::DynArray
            | Core::Map
            | Core::Simd
            | Core::EnumArray
            | Core::FixedDynArray
            // M7.5: `{data, index}`.
            | Core::SoaPointer
            // M7: in memory, like a struct of its backing type's size.
            | Core::BitField
            | Core::Complex(_)
            | Core::Quaternion(_)
    ) || t.native().int_ty().is_some_and(|i| i.is_wide())
}

/// [`is_aggregate`], with 128-bit `bit_set`s (M5), which only the type table can tell.
pub fn is_aggregate_in(tt: &TypeTable, t: TypeId) -> bool {
    is_aggregate(t) || tt.is_wide_bit_set(t)
}

/// The OIR scalar type of a non-aggregate type (enums and bit_sets by their size).
pub fn scalar_ty(tt: &mut TypeTable, t: TypeId) -> Ty {
    match t.core() {
        Core::Enum | Core::BitSet => match tt.size_of(t).unwrap_or(8) {
            1 => Ty::I8,
            2 => Ty::I16,
            4 => Ty::I32,
            _ => Ty::I64,
        },
        _ => t.oir(),
    }
}

/// Is `t` signed for extension purposes?
fn signed(tt: &TypeTable, t: TypeId) -> bool {
    match t.core() {
        Core::Enum => {
            let b = tt.base(t).unwrap_or(t);
            match tt.kind(b) {
                TypeKind::Enum(e) => e.base.signed(),
                _ => false,
            }
        }
        _ => t.signed(),
    }
}

/// A scalar parameter or result: Apple arm64 has the caller (results: the callee) extend
/// 8- and 16-bit integers in the C convention.
pub fn scalar_param(tt: &mut TypeTable, t: TypeId, mode: Mode) -> AbiParam {
    let ty = scalar_ty(tt, t);
    let ext = if mode == Mode::C && matches!(ty, Ty::I8 | Ty::I16) && t.core() != Core::BitSet {
        if signed(tt, t) { Ext::Sext } else { Ext::Zext }
    } else {
        Ext::None
    };
    AbiParam { ty, ext }
}

fn int_part(size: u64, mode: Mode) -> Ty {
    match (mode, size) {
        (Mode::Odin, 1) => Ty::I8,
        (Mode::Odin, 2) => Ty::I16,
        (Mode::Odin, 3 | 4) => Ty::I32,
        _ => Ty::I64,
    }
}

/// Classification of an argument (`Parts` without register assignment).
pub fn classify_arg(tt: &mut TypeTable, t: TypeId, mode: Mode) -> Pass {
    if !is_aggregate_in(tt, t) {
        return Pass::Scalar(scalar_param(tt, t, mode));
    }
    let size = tt.size_of(t).expect("checked types have a layout");
    // C: short vectors and their homogeneous aggregates go in SIMD registers (M7.5).
    if mode == Mode::C
        && let Some((ty, vsize, n)) = hva(tt, t)
        && n <= 4
    {
        return Pass::Parts((0..n).map(|i| Part { ty, off: i * vsize }).collect());
    }
    if let Some((e, n)) = hfa(tt, t)
        && n <= 4
    {
        return Pass::Parts((0..n).map(|i| Part { ty: e, off: i * e.bytes() }).collect());
    }
    match size {
        0 => Pass::Ignore,
        1..=8 => Pass::Parts(vec![Part { ty: int_part(size, mode), off: 0 }]),
        9..=16 => Pass::Parts(vec![Part { ty: Ty::I64, off: 0 }, Part { ty: Ty::I64, off: 8 }]),
        _ => Pass::Indirect,
    }
}

/// Classification of a single result.
pub fn classify_ret(tt: &mut TypeTable, t: TypeId, mode: Mode) -> RetPass {
    match classify_arg(tt, t, mode) {
        Pass::Ignore => RetPass::Void,
        Pass::Scalar(p) => RetPass::Scalar(p),
        Pass::Parts(mut p) => {
            if p.len() == 1 && p[0].ty.is_int() {
                p[0].ty = Ty::I64; // the aggregate is in the low bits of x0
            }
            RetPass::Parts(p)
        }
        Pass::Indirect => RetPass::Sret,
    }
}

/// Assignment state of the AAPCS64 argument registers and stack (Apple rules), mirroring
/// the backends' scalar assignment so fillers can be placed exactly.
struct Alloc {
    params: Vec<AbiParam>,
    ngrn: u32,
    nsrn: u32,
    nsaa: u32,
    /// Where this simulation puts each parameter (M7.5): a register (class, number) or a
    /// stack offset; compared with the native backend's assignment (`check_locations`).
    locs: Vec<Loc>,
}

/// A parameter location as [`Alloc`] predicts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loc {
    Reg { float: bool, n: u8 },
    Stack(u32),
}

impl Alloc {
    fn push(&mut self, ty: Ty, ext: Ext) -> u32 {
        let idx = self.params.len() as u32;
        self.params.push(AbiParam { ty, ext });
        let float = ty.is_simd_reg();
        let n = if float { &mut self.nsrn } else { &mut self.ngrn };
        if *n < 8 {
            self.locs.push(Loc::Reg { float, n: *n as u8 });
            *n += 1;
        } else {
            let size = ty.bytes();
            let off = self.nsaa.div_ceil(size) * size;
            self.locs.push(Loc::Stack(off));
            self.nsaa = off + size;
        }
        idx
    }
    /// Consume the remaining registers of a class (AAPCS64 C.11 / C.13).
    fn exhaust(&mut self, float: bool) {
        while (if float { self.nsrn } else { self.ngrn }) < 8 {
            self.push(if float { Ty::F64 } else { Ty::I64 }, Ext::None);
        }
    }
    /// Add the parts of one aggregate as a unit; returns the index of the first part.
    fn parts(&mut self, parts: &[Part], align16: bool) -> u32 {
        let float = parts[0].ty.is_simd_reg();
        let n = parts.len() as u32;
        // Darwin: a 16-byte-aligned aggregate (an `i128` in clang's and the official
        // compiler's lowering) takes the next two registers without the AAPCS64 C.9
        // even-pair rounding; on the stack it stays 16-byte aligned (measured with clang,
        // docs/ABI.md).
        let used = if float { self.nsrn } else { self.ngrn };
        if used + n > 8 {
            self.exhaust(float);
            if !float && align16 {
                // 16-byte alignment on the stack.
                while !(self.nsaa.div_ceil(8) * 8).is_multiple_of(16) {
                    self.push(Ty::I64, Ext::None);
                }
            }
        }
        let first = self.params.len() as u32;
        for p in parts {
            self.push(p.ty, Ext::None);
        }
        first
    }
}

/// Lower a procedure signature. `results` are the source results in order.
pub fn lower_sig(tt: &mut TypeTable, params: &[TypeId], results: &[TypeId], mode: Mode) -> Lowered {
    lower_sig_ctx(tt, params, results, mode, mode == Mode::Odin)
}

/// [`lower_sig`] with an explicit choice of the `context` parameter: `"contextless"`
/// procedures use the Odin rules without it (M4).
pub fn lower_sig_ctx(tt: &mut TypeTable, params: &[TypeId], results: &[TypeId], mode: Mode, has_ctx: bool) -> Lowered {
    let mut a = Alloc { params: Vec::new(), ngrn: 0, nsrn: 0, nsaa: 0, locs: Vec::new() };
    // Results first: an indirect result occupies OIR parameter 0 (x8).
    let mut results_l = match results.len() {
        0 => Results::Single(RetPass::Void),
        1 => Results::Single(classify_ret(tt, results[0], mode)),
        _ => {
            let tuple = tuple_type(tt, results);
            match classify_ret(tt, tuple, mode) {
                RetPass::Sret => Results::Split { out: Vec::new(), last: classify_ret(tt, results[results.len() - 1], mode) },
                ret => {
                    let offsets = tt.field_offsets(tuple).expect("tuple layout").iter().map(|&o| o as u32).collect();
                    Results::Tuple { tuple, offsets, ret }
                }
            }
        }
    };
    let sret = matches!(results_l, Results::Single(RetPass::Sret) | Results::Split { last: RetPass::Sret, .. });
    if sret {
        a.params.push(AbiParam::new(Ty::Ptr)); // x8: does not consume x0
        a.locs.push(Loc::Reg { float: false, n: 8 });
    }
    let mut lp = Vec::with_capacity(params.len());
    for &t in params {
        let pass = classify_arg(tt, t, mode);
        let first = match &pass {
            Pass::Ignore => a.params.len() as u32,
            Pass::Scalar(p) => a.push(p.ty, p.ext),
            Pass::Parts(parts) => {
                let align16 = tt.align_of(t).unwrap_or(1) == 16;
                a.parts(parts, align16)
            }
            Pass::Indirect => a.push(Ty::Ptr, Ext::None),
        };
        lp.push((pass, first));
    }
    if let Results::Split { out, .. } = &mut results_l {
        for _ in 0..results.len() - 1 {
            out.push(a.push(Ty::Ptr, Ext::None));
        }
    }
    let ctx = has_ctx.then(|| a.push(Ty::Ptr, Ext::None));
    let ret_pass = match &results_l {
        Results::Single(r) | Results::Tuple { ret: r, .. } | Results::Split { last: r, .. } => r.clone(),
    };
    let (ret, rets) = match ret_pass {
        RetPass::Void | RetPass::Sret => (None, Vec::new()),
        RetPass::Scalar(p) => (Some(p), Vec::new()),
        RetPass::Parts(parts) => {
            let mut it = parts.iter().map(|p| AbiParam::new(p.ty));
            (it.next(), it.collect())
        }
    };
    // "contextless" procedures use the Odin aggregate rules without a context: C in OIR.
    let cc = if mode == Mode::Odin && has_ctx { CallConv::Odin } else { CallConv::C };
    let sig = Sig { params: a.params, ret, rets, sret, cc };
    if cfg!(any(debug_assertions, test)) {
        check_locations(&sig, &a.locs);
    }
    Lowered { sig, params: lp, results: results_l, ctx }
}

/// The filler placement above is only right if [`Alloc`] assigns registers and stack
/// exactly as the backends do (M7.5: INVARIANTS §9 item 3; the two algorithms were
/// duplicated with nothing comparing them). Checked in debug builds against the native
/// backend's assignment, when it is built in.
fn check_locations(sig: &Sig, locs: &[Loc]) {
    #[cfg(feature = "native")]
    {
        use codegen_native::ParamLoc;
        let backend: Vec<Loc> = codegen_native::param_locations(sig)
            .into_iter()
            .map(|l| match l {
                ParamLoc::Reg { float, n } => Loc::Reg { float, n },
                ParamLoc::Stack(o) => Loc::Stack(o),
            })
            .collect();
        assert_eq!(locs, &backend[..], "abi::Alloc and the native backend place the parameters of {sig:?} differently");
    }
    #[cfg(not(feature = "native"))]
    let _ = (sig, locs);
}

/// The tuple of several results: a struct with fields `0`, `1`, ... (natural layout).
pub fn tuple_type(tt: &mut TypeTable, results: &[TypeId]) -> TypeId {
    use crate::types::table::{Field, StructType};
    let fields = results.iter().enumerate().map(|(i, &ty)| Field::plain(tt.names.intern(&i.to_string()), ty)).collect();
    tt.intern(TypeKind::Struct(StructType { fields, ..Default::default() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::IntTy;
    use crate::types::table::{Field, StructType};

    fn st(tt: &mut TypeTable, fields: &[TypeId]) -> TypeId {
        let fields = fields.iter().enumerate().map(|(i, &ty)| Field::plain(tt.names.intern(&format!("f{i}")), ty)).collect();
        tt.intern(TypeKind::Struct(StructType { fields, ..Default::default() }))
    }
    const I64: TypeId = TypeId::int(IntTy::I64);
    const I32: TypeId = TypeId::int(IntTy::I32);
    const U8: TypeId = TypeId::int(IntTy::U8);

    /// M7.5: `abi::Alloc`'s register and stack assignment (which places the fillers) agrees
    /// with the native backend's for many signatures mixing scalars, HFAs, small and 16-byte
    /// aligned aggregates, indirect arguments and results, in both conventions
    /// (`check_locations`, run by `lower_sig_ctx` in tests and debug builds).
    #[test]
    #[cfg(feature = "native")]
    fn filler_placement_matches_the_backend() {
        let mut tt = TypeTable::new();
        let hfa4 = st(&mut tt, &[TypeId::F32; 4]);
        let hfa3d = st(&mut tt, &[TypeId::F64; 3]);
        let s3 = st(&mut tt, &[U8, U8, U8]);
        let s12 = st(&mut tt, &[I32, I32, I32]);
        let wide = TypeId::int(IntTy::I128);
        let w2 = st(&mut tt, &[wide]);
        let big = st(&mut tt, &[I64, I64, I64]);
        let pool = [I64, I32, U8, TypeId::F64, TypeId::F32, hfa4, hfa3d, s3, s12, wide, w2, big, TypeId::STRING];
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for _ in 0..4000 {
            let np = next(14);
            let params: Vec<TypeId> = (0..np).map(|_| pool[next(pool.len())]).collect();
            let nr = next(3);
            let results: Vec<TypeId> = (0..nr).map(|_| pool[next(pool.len())]).collect();
            let mode = if next(2) == 0 { Mode::C } else { Mode::Odin };
            // Panics (with both assignments) on any difference.
            lower_sig_ctx(&mut tt, &params, &results, mode, mode == Mode::Odin && next(2) == 0);
        }
    }

    #[test]
    fn classification() {
        let mut tt = TypeTable::new();
        let h2 = st(&mut tt, &[TypeId::F32, TypeId::F32]);
        assert_eq!(hfa(&mut tt, h2), Some((Ty::F32, 2)));
        let mixed = st(&mut tt, &[TypeId::F32, TypeId::F64]);
        assert_eq!(hfa(&mut tt, mixed), None);
        let a5 = tt.array(5, TypeId::F64);
        assert_eq!(hfa(&mut tt, a5), Some((Ty::F64, 5)));
        assert_eq!(classify_arg(&mut tt, a5, Mode::C), Pass::Indirect);
        let s3 = st(&mut tt, &[U8, U8, U8]);
        assert_eq!(classify_arg(&mut tt, s3, Mode::C), Pass::Parts(vec![Part { ty: Ty::I64, off: 0 }]));
        assert_eq!(classify_arg(&mut tt, s3, Mode::Odin), Pass::Parts(vec![Part { ty: Ty::I32, off: 0 }]));
        assert_eq!(classify_ret(&mut tt, s3, Mode::Odin), RetPass::Parts(vec![Part { ty: Ty::I64, off: 0 }]));
        let s12 = st(&mut tt, &[I32, I32, I32]);
        assert_eq!(classify_arg(&mut tt, s12, Mode::C), Pass::Parts(vec![Part { ty: Ty::I64, off: 0 }, Part { ty: Ty::I64, off: 8 }]));
        assert_eq!(classify_arg(&mut tt, TypeId::STRING, Mode::Odin).clone(), Pass::Parts(vec![Part { ty: Ty::I64, off: 0 }, Part { ty: Ty::I64, off: 8 }]));
    }

    #[test]
    fn fillers_and_results() {
        let mut tt = TypeTable::new();
        let s16 = st(&mut tt, &[I64, I64]);
        // Seven integers then a 16-byte aggregate: x7 is skipped, the aggregate goes on the stack.
        let mut ps = vec![I64; 7];
        ps.push(s16);
        let l = lower_sig(&mut tt, &ps, &[], Mode::C);
        assert_eq!(l.sig.params.len(), 10);
        assert_eq!(l.params[7].1, 8);
        // A big result goes through x8; three-int results split in the Odin convention.
        let big = st(&mut tt, &[I64, I64, I64]);
        let l = lower_sig(&mut tt, &[I64], &[big], Mode::C);
        assert!(l.sig.sret && l.sig.params.len() == 2 && l.params[0].1 == 1);
        let l = lower_sig(&mut tt, &[I64], &[I64, I64, I64], Mode::Odin);
        assert!(matches!(&l.results, Results::Split { out, last: RetPass::Scalar(_) } if out == &vec![1, 2]));
        assert_eq!(l.ctx, Some(3));
        let l = lower_sig(&mut tt, &[], &[I64, TypeId::BOOL], Mode::Odin);
        assert!(matches!(&l.results, Results::Tuple { .. }));
        assert_eq!((l.sig.ret.map(|p| p.ty), l.sig.rets.len()), (Some(Ty::I64), 1));
        let l = lower_sig(&mut tt, &[], &[TypeId::F32, TypeId::F32], Mode::Odin);
        assert_eq!((l.sig.ret.map(|p| p.ty), l.sig.rets.len()), (Some(Ty::F32), 1));
    }
}
