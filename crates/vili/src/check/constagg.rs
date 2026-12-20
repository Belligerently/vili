//! Parts of constant compound literals (M7.5): a constant index or a field selector applied
//! to a constant aggregate is itself a constant (upstream `get_constant_field_single`,
//! `get_constant_field`). `vectors[0].s` with `vectors :: []V{{"abc", 1}, ..}` is the
//! constant string `"abc"`, usable in `#hash`, `#assert` and constant declarations.
//!
//! Vili keeps a constant aggregate as its compound literal expression (`SymKind::ConstExpr`).
//! A part that is itself a compound literal is recorded in `Checker::const_aggs`, so a
//! further index or selector can continue from it. A scalar part becomes the operand's
//! constant value.
//!
//! As upstream, an element a constant array literal does not give (a `[N]T{0 = a}` without
//! index 1, a `#partial [E]T` without a case) cannot be indexed as a constant: "Cannot index a
//! constant 'K' with index i". A struct field a literal leaves out is the field's zero value.

use super::*;
use crate::types::TypeKind;

/// A part of a constant aggregate.
pub(super) enum ConstPart {
    /// A scalar constant.
    Val(ConstVal),
    /// A nested constant compound literal, in instance `inst`.
    Agg(ExprId, u32),
    /// Something upstream treats as constant that Vili does not fold (a procedure, `nil`,
    /// a type): the operand stays a run-time value.
    Opaque,
}

impl<'a> Checker<'a> {
    /// Does `e` select a field of a constant `#soa` array (`STUFF.name`, upstream issue
    /// 7700: the array of that field of each element)? Vili does not fold those as
    /// constants; where a constant is required this is reported as unsupported rather than
    /// as an error in the program (M7.5).
    pub(super) fn uses_const_soa_field(&self, e: &Expr) -> bool {
        match e.kind {
            ExprKind::Selector { x, .. } => {
                let xe = self.ex(x);
                self.const_agg_of(xe).is_some_and(|(agg, inst)| {
                    let saved = self.out.inst.replace(inst);
                    let soa = matches!(self.base_kind(self.out.ty(agg)), Some(TypeKind::Struct(st)) if st.soa.is_some());
                    self.out.inst.set(saved);
                    soa
                }) || self.uses_const_soa_field(xe)
            }
            ExprKind::Paren(x) | ExprKind::Unary { x, .. } | ExprKind::Index { x, .. } => self.uses_const_soa_field(self.ex(x)),
            ExprKind::Binary { l, r, .. } => self.uses_const_soa_field(self.ex(l)) || self.uses_const_soa_field(self.ex(r)),
            ExprKind::Call { callee, args } => {
                self.uses_const_soa_field(self.ex(callee)) || self.ls(args).iter().any(|&a| self.uses_const_soa_field(self.ex(a)))
            }
            _ => false,
        }
    }

    /// The error for `e`, which is not a constant where one is required: unsupported when
    /// it uses a field of a constant `#soa` array (`uses_const_soa_field`).
    pub(super) fn not_constant<T>(&self, e: &Expr, span: Span, cat: Category, msg: String) -> PResult<T> {
        if self.uses_const_soa_field(e) {
            return err(at(span), Category::Unsupported, "a field of a constant #soa array is not folded to a constant by Vili yet");
        }
        err(at(span), cat, msg)
    }

    /// The constant compound literal (and its instance) that `x` denotes, if any.
    pub(super) fn const_agg_of(&self, x: &Expr) -> Option<(ExprId, u32)> {
        let x = strip_parens(self.file, x);
        if let Some(&a) = self.const_aggs.get(&self.out.key(x.id.0)) {
            return Some(a);
        }
        match x.kind {
            ExprKind::Ident(_) | ExprKind::Selector { .. } => match self.out.ident(x.id).map(|s| &self.out.syms[s].kind) {
                Some(&SymKind::ConstExpr { expr, inst, .. }) if matches!(self.ex(expr).kind, ExprKind::Compound { .. }) => Some((expr, inst)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The value of a constant compound literal as text: its leaf constants in order, with
    /// the elements a literal leaves out as their zero values. `None` when a leaf is not a
    /// constant Vili folds. Two literals with the same text are the same value.
    pub(super) fn const_agg_key(&self, agg: ExprId, inst: u32) -> Option<String> {
        let mut out = String::new();
        self.agg_key_in(agg, inst, &mut out).then_some(out)
    }

    fn agg_key_in(&self, agg: ExprId, inst: u32, out: &mut String) -> bool {
        let saved = self.out.inst.replace(inst);
        let t = self.out.ty(agg);
        let shape = match self.base_kind(t) {
            Some(TypeKind::Struct(st)) if st.soa.is_none() && !st.raw_union => Some((st.fields.len() as u64, None)),
            Some(TypeKind::Array { len, elem } | TypeKind::EnumArray { len, elem, .. } | TypeKind::Simd { len, elem }) => Some((len, Some(elem))),
            _ => None,
        };
        self.out.inst.set(saved);
        let Some((n, elem)) = shape else { return false };
        out.push('{');
        for i in 0..n as i128 {
            let part = match self.const_part(agg, inst, i) {
                Ok(p) => p,
                Err(()) => match elem {
                    Some(e) => self.zero_part(e),
                    None => return false,
                },
            };
            match part {
                ConstPart::Val(ConstVal::Float(f)) => out.push_str(&format!("f{:x},", f.to_f64().to_bits())),
                ConstPart::Val(v) => out.push_str(&format!("{v:?},")),
                ConstPart::Agg(a, j) => {
                    if !self.agg_key_in(a, j, out) {
                        return false;
                    }
                    out.push(',');
                }
                ConstPart::Opaque => return false,
            }
        }
        out.push('}');
        true
    }

    /// Element or field `index` of the constant compound literal `agg` (in instance `inst`),
    /// where `index` is zero-based (an enumerated array's index minus its minimum). `Err(())`
    /// when the literal does not give that array element.
    pub(super) fn const_part(&self, agg: ExprId, inst: u32, index: i128) -> Result<ConstPart, ()> {
        let saved = self.out.inst.replace(inst);
        let r = self.const_part_in(agg, index);
        self.out.inst.set(saved);
        r
    }

    fn const_part_in(&self, agg: ExprId, index: i128) -> Result<ConstPart, ()> {
        let e = self.ex(agg);
        let ExprKind::Compound { elems, .. } = e.kind else { return Ok(ConstPart::Opaque) };
        let t = self.out.ty(agg);
        let elems = self.ls(elems);
        let value_of = |el: ExprId| match self.ex(el).kind {
            ExprKind::FieldValue { value, .. } => value,
            _ => el,
        };
        match self.base_kind(t) {
            Some(TypeKind::Struct(st)) if st.soa.is_none() => {
                // A field the literal sets, by name or position; otherwise its zero value.
                let found = elems.iter().enumerate().find(|(k, el)| match self.out.field_elems.get(&self.out.key(el.0)) {
                    Some(&i) => i as i128 == index,
                    None => !matches!(self.ex(**el).kind, ExprKind::FieldValue { .. }) && *k as i128 == index,
                });
                match found {
                    Some((_, &el)) => Ok(self.part_of(value_of(el))),
                    None => Ok(st.fields.get(index as usize).map_or(ConstPart::Opaque, |f| self.zero_part(f.ty))),
                }
            }
            Some(TypeKind::Array { .. } | TypeKind::EnumArray { .. } | TypeKind::Slice(_) | TypeKind::Simd { .. }) => {
                let named = elems.first().is_some_and(|&el| matches!(self.ex(el).kind, ExprKind::FieldValue { .. }));
                if !named {
                    return elems.get(index as usize).map(|&el| self.part_of(el)).ok_or(());
                }
                for &el in elems {
                    let Some(&lo) = self.out.field_elems.get(&self.out.key(el.0)) else { continue };
                    let n = self.out.field_ranges.get(&self.out.key(el.0)).copied().unwrap_or(1);
                    if (lo as i128..lo as i128 + n as i128).contains(&index) {
                        return Ok(self.part_of(value_of(el)));
                    }
                }
                Err(())
            }
            _ => Ok(ConstPart::Opaque),
        }
    }

    /// The constant an element expression holds.
    fn part_of(&self, el: ExprId) -> ConstPart {
        let x = strip_parens(self.file, self.ex(el));
        if let Some(v) = self.out.const_of(x.id) {
            return ConstPart::Val(v.clone());
        }
        if matches!(x.kind, ExprKind::Compound { .. }) {
            return ConstPart::Agg(x.id, self.out.inst.get());
        }
        match self.const_agg_of(x) {
            Some((e, i)) => ConstPart::Agg(e, i),
            None => ConstPart::Opaque,
        }
    }

    /// The zero value of a field a constant struct literal leaves out, for the scalar types
    /// Vili folds.
    fn zero_part(&self, t: TypeId) -> ConstPart {
        if t.is_integer() {
            ConstPart::Val(ConstVal::Int(BigInt::from_i128(0)))
        } else if t.is_float() {
            ConstPart::Val(ConstVal::Float(FVal::F64(0.0)))
        } else if t.is_boolean() {
            ConstPart::Val(ConstVal::Bool(false))
        } else if t.core() == Core::String {
            ConstPart::Val(ConstVal::Str(Rc::from(&b""[..])))
        } else {
            ConstPart::Opaque
        }
    }

    /// Fold `e` (an index or field selector of the constant aggregate `x`) into `op`.
    pub(super) fn fold_const_part(&mut self, e: &Expr, x: &Expr, index: i128, op: &mut Operand) -> PResult<()> {
        let Some((agg, inst)) = self.const_agg_of(x) else { return Ok(()) };
        match self.const_part(agg, inst, index) {
            // A union or `any` element holds its value as a variant: not a constant of the
            // element's own type, so it is read from the constant's data (M7.5: `CS[0].u` of
            // `CS :: [2]S{{1}, {f32(2.5)}}` with a union field `u` was an internal error).
            Ok(ConstPart::Val(_)) if matches!(op.ty.core(), Core::Union | Core::Any) => {
                self.const_variant_elems.insert(self.out.key(e.id.0));
            }
            Ok(ConstPart::Val(v)) => {
                op.val = Some(v);
                op.addr = false;
            }
            Ok(ConstPart::Agg(a, i)) => {
                self.const_aggs.insert(self.out.key(e.id.0), (a, i));
                op.addr = false;
            }
            Ok(ConstPart::Opaque) => {}
            Err(()) => return err(at(x.span), Category::InvalidOp, format!("Cannot index a constant '{}' with index {index}", self.text(x))),
        }
        Ok(())
    }
}

/// An element of a constant compound literal, for comparisons: its index (when it has one
/// as upstream `compound_lit_elem_index` defines it) and its value.
struct LitElem {
    index: Option<i128>,
    part: ConstPart,
}

impl<'a> Checker<'a> {
    /// Upstream `is_type_constant_type`: a basic type that has constants, `typeid`, a
    /// bit_set or procedure type, or an array of those. An enum is its backing integer
    /// (upstream `core_type`; M7.5: `$kind: Sort_Kind` was refused).
    pub(super) fn is_constant_type(&self, t: TypeId) -> bool {
        match self.base_kind(t) {
            Some(TypeKind::Array { elem, .. } | TypeKind::EnumArray { elem, .. } | TypeKind::Simd { elem, .. }) => self.is_constant_type(elem),
            _ => {
                t.is_numeric()
                    || t.is_any_float()
                    || t.is_boolean()
                    || t.is_complex_like()
                    || matches!(
                        t.core(),
                        Core::String | Core::Cstring | Core::String16 | Core::Cstring16 | Core::Typeid | Core::BitSet | Core::Proc | Core::Enum
                    )
            }
        }
    }

    /// The constant compound literal `x` is or denotes, if any.
    pub(super) fn const_lit_of(&self, x: &Expr) -> Option<(ExprId, u32)> {
        let s = strip_parens(self.file, x);
        if matches!(s.kind, ExprKind::Compound { .. }) && self.is_const_compound(s) {
            return Some((s.id, self.out.inst.get()));
        }
        self.const_agg_of(x)
    }

    /// The elements of the constant compound literal `agg` in instance `inst`.
    fn lit_elems(&self, agg: ExprId, inst: u32) -> Vec<LitElem> {
        let saved = self.out.inst.replace(inst);
        let ExprKind::Compound { elems, .. } = self.ex(agg).kind else { unreachable!("a compound literal") };
        let r = self
            .ls(elems)
            .iter()
            .enumerate()
            .map(|(k, &el)| match self.ex(el).kind {
                ExprKind::FieldValue { value, .. } => {
                    let ranged = self.out.field_ranges.contains_key(&self.out.key(el.0));
                    let index = if ranged { None } else { self.out.field_elems.get(&self.out.key(el.0)).map(|&i| i as i128) };
                    LitElem { index, part: self.part_of(value) }
                }
                _ => LitElem { index: Some(k as i128), part: self.part_of(el) },
            })
            .collect();
        self.out.inst.set(saved);
        r
    }

    /// `x op y` for two constant compound literals, `op` being `==` or `!=`, as upstream
    /// `compare_exact_values_compound_lit` (M7.5, upstream test 7260): literals with different
    /// numbers of elements compare as false for both operators; with `field = value`
    /// elements, the elements are compared in index order; otherwise in order. `None` when an
    /// element is not a value Vili folds.
    pub(super) fn compare_const_lits(&self, op: BinaryOp, x: (ExprId, u32), y: (ExprId, u32)) -> Option<bool> {
        let test = op == BinaryOp::Eq;
        let (mut xs, mut ys) = (self.lit_elems(x.0, x.1), self.lit_elems(y.0, y.1));
        if xs.len() != ys.len() {
            return Some(false);
        }
        let named = |l: &Self, id: ExprId| {
            let saved = l.out.inst.replace(if id == x.0 { x.1 } else { y.1 });
            let ExprKind::Compound { elems, .. } = l.ex(id).kind else { unreachable!() };
            let n = l.ls(elems).first().is_some_and(|&el| matches!(l.ex(el).kind, ExprKind::FieldValue { .. }));
            l.out.inst.set(saved);
            n
        };
        if (named(self, x.0) || named(self, y.0)) && xs.iter().chain(ys.iter()).all(|e| e.index.is_some()) {
            xs.sort_by_key(|e| e.index);
            ys.sort_by_key(|e| e.index);
            for (a, b) in xs.iter().zip(&ys) {
                if a.index != b.index || self.compare_parts(op, &a.part, &b.part)? != test {
                    return Some(!test);
                }
            }
            return Some(test);
        }
        for (a, b) in xs.iter().zip(&ys) {
            if self.compare_parts(op, &a.part, &b.part)? != test {
                return Some(!test);
            }
        }
        Some(test)
    }

    fn compare_parts(&self, op: BinaryOp, a: &ConstPart, b: &ConstPart) -> Option<bool> {
        match (a, b) {
            (ConstPart::Val(ConstVal::Typeid(p)), ConstPart::Val(ConstVal::Typeid(q))) => {
                let same = self.out.tt.typeid_of(*p) == self.out.tt.typeid_of(*q);
                Some(if op == BinaryOp::Eq { same } else { !same })
            }
            (ConstPart::Val(p), ConstPart::Val(q)) => Some(fold_compare(op, p, q)),
            (&ConstPart::Agg(p, pi), &ConstPart::Agg(q, qi)) => self.compare_const_lits(op, (p, pi), (q, qi)),
            _ => None,
        }
    }
}
