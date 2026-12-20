//! `#soa` arrays (M7): the struct-of-arrays types `#soa[N]T`, `#soa[]T` and
//! `#soa[dynamic]T` (upstream `make_soa_struct_internal`, `soa_columns_of`).
//!
//! An `#soa` type is a struct of columns, one per field of its struct element (or `x y z w`
//! of an array element of at most 4 elements), each `[N]F` for `#soa[N]T` and `[^]F`
//! otherwise; then `__$len: int` (not `#soa[N]T`), then `__$cap: int` and `allocator`
//! (`#soa[dynamic]T`). Its identity is structural, as upstream compares `soa_kind`,
//! `soa_count`, `soa_elem` and the fields.
//!
//! Not supported (explicit diagnostics): `#soa[dynamic; N]T`, `#soa_split` fields, `#soa`
//! pointers (`&s[i]`, `for &v in s`) and `#soa` compound literals.

use super::*;
use crate::types::{Field, SoaInfo, SoaKind, StructType, TypeKind};

impl<'a> Checker<'a> {
    /// The `#soa` array type of `kind` with element `elem` (`count` for `#soa[N]T`).
    pub(super) fn soa_type(&mut self, kind: SoaKind, elem: TypeId, count: u64, elem_span: Span) -> PResult<TypeId> {
        let bad = |c: &Self| {
            err(
                at(elem_span),
                Category::TypeMismatch,
                format!("Invalid type for an #soa array, expected a struct or array of length 4 or below, got '{}'", c.tname(elem)),
            )
        };
        // The element's fields: (name, type, tag).
        let cols: Vec<(String, TypeId, Option<Box<str>>)> = match self.base_kind(elem) {
            Some(TypeKind::Struct(st)) if st.soa.is_some() => {
                return err(
                    at(elem_span),
                    Category::TypeMismatch,
                    format!("Invalid type for an #soa array, the element type cannot be an #soa type, got '{}'", self.tname(elem)),
                );
            }
            Some(TypeKind::Struct(st)) => st.fields.iter().map(|f| (self.out.tt.names.get(f.name).to_string(), f.ty, f.tag.clone())).collect(),
            Some(TypeKind::Array { len, elem: ae }) if len <= 4 => ["x", "y", "z", "w"][..len as usize].iter().map(|n| (n.to_string(), ae, None)).collect(),
            None if elem.core() == Core::Struct => {
                return err(
                    at(elem_span),
                    Category::Unsupported,
                    format!("an #soa array of '{}' while it is being declared is not supported by Vili yet", self.tname(elem)),
                );
            }
            _ => return bad(self),
        };
        let mut fields: Vec<Field> = Vec::with_capacity(cols.len() + 3);
        for (name, ft, tag) in cols {
            let ct = match kind {
                SoaKind::Fixed | SoaKind::FixedDynamic => self.out.tt.intern(TypeKind::Array { len: count, elem: ft }),
                _ => self.out.tt.intern(TypeKind::MultiPointer(ft)),
            };
            let sym = self.out.tt.names.intern(&name);
            fields.push(Field { name: sym, ty: ct, using: false, subtype: false, tag });
        }
        if kind != SoaKind::Fixed {
            let len = self.out.tt.names.intern("__$len");
            fields.push(Field::plain(len, TypeId::int(IntTy::Int)));
        }
        if kind == SoaKind::Dynamic {
            let cap = self.out.tt.names.intern("__$cap");
            fields.push(Field::plain(cap, TypeId::int(IntTy::Int)));
            let a = self.runtime_sym("Allocator", elem_span)?;
            let SymKind::TypeName(aty) = self.out.syms[a].kind else { unreachable!("runtime.Allocator is a type") };
            let an = self.out.tt.names.intern("allocator");
            fields.push(Field::plain(an, aty));
        }
        let st = StructType {
            fields: fields.into(),
            soa: Some(SoaInfo { kind, elem, count: if matches!(kind, SoaKind::Fixed | SoaKind::FixedDynamic) { count } else { 0 } }),
            ..Default::default()
        };
        Ok(self.out.tt.intern(TypeKind::Struct(st)))
    }

    /// `#soa[N]T`, `#soa[]T` or `#soa[dynamic]T` written as the directive applied to `ty`.
    pub(super) fn resolve_soa(&mut self, e: &Expr, ty: &Expr) -> PResult<TypeId> {
        let (kind, count, elem) = match ty.kind {
            ExprKind::ArrayType { len: Some(len), elem } => (SoaKind::Fixed, self.const_count(self.ex(len), "#soa array length")?, elem),
            ExprKind::ArrayType { len: None, .. } => {
                return err(at(e.span), Category::InvalidOp, "#soa fixed length arrays must specify their length and cannot use ?");
            }
            ExprKind::SliceType(elem) => (SoaKind::Slice, 0, elem),
            // `#soa ^S` (M7.5, upstream `Ast_PointerType` under `#soa`): an element of the
            // `#soa` array type `S`.
            ExprKind::PointerType(inner) => {
                let ie = self.ex(inner);
                let st = self.resolve_type(ie)?;
                if self.soa_of(st).is_none() {
                    return err(at(e.span), Category::InvalidOp, "#soa pointers require an #soa record type as the element");
                }
                return Ok(self.out.tt.soa_pointer(st));
            }
            ExprKind::DynArrayType(elem) => (SoaKind::Dynamic, 0, elem),
            // M7.5 (core:fmt and core:runtime tests).
            ExprKind::FixedDynArrayType { cap, elem } => (SoaKind::FixedDynamic, self.const_count(self.ex(cap), "#soa array capacity")?, elem),
            _ => return err(at(e.span), Category::InvalidOp, "#soa only applies to array, slice and dynamic array types"),
        };
        let ee = self.ex(elem);
        let et = self.resolve_type(ee)?;
        self.soa_type(kind, et, count, ee.span)
    }

    /// The `#soa` descriptor and fields of `t` (through named types), if it is one.
    pub(super) fn soa_of(&self, t: TypeId) -> Option<(SoaInfo, std::rc::Rc<[Field]>)> {
        match self.base_kind(t) {
            Some(TypeKind::Struct(StructType { soa: Some(s), fields, .. })) => Some((s, fields)),
            _ => None,
        }
    }

    /// Whether `e` (parentheses stripped) indexes an `#soa` array, directly or through a
    /// pointer.
    pub(super) fn is_soa_index(&self, e: &Expr) -> bool {
        let ExprKind::Index { x, .. } = e.kind else { return false };
        let t = self.out.types[x.0 as usize];
        let t = match self.base_kind(t) {
            Some(TypeKind::Pointer(inner)) => inner,
            _ => t,
        };
        self.soa_of(t).is_some()
    }

    /// `soa_zip(a, b, ..)` / `soa_zip(x = a, y = b, ..)` (M7, upstream
    /// `check_builtin_procedure`): an `#soa[]` slice over the slices' elements. Its element is
    /// the hint's (an `#soa[]` struct whose fields match the arguments by name, or by
    /// position, with identical types), else an anonymous struct of the arguments' names
    /// (`_0`, `_1`, .. when not named).
    pub(super) fn soa_zip_builtin(&mut self, e: &Expr, callee: &Expr, args: &'a [ExprId], hint: Option<TypeId>) -> PResult<Operand> {
        let name = self.text(callee).to_string();
        if args.is_empty() {
            let close = close_paren(e.span);
            return err(close, Category::ArgCount, format!("Too few arguments for '{name}', expected 1, got 0"));
        }
        let named = |s: &Self, a: ExprId| matches!(s.ex(a).kind, ExprKind::FieldValue { .. });
        let first_named = named(self, args[0]);
        if let Some(&a) = args.iter().find(|&&a| named(self, a) != first_named) {
            return err(
                at(self.ex(a).span),
                Category::Syntax,
                format!("Mixture of 'field = value' and value elements in the procedure call '{name}' is not allowed"),
            );
        }
        let mut names: Vec<String> = Vec::with_capacity(args.len());
        let mut types: Vec<TypeId> = Vec::with_capacity(args.len());
        for &a in args {
            let ae = self.ex(a);
            let (fname, value) = match ae.kind {
                ExprKind::FieldValue { field, value } => {
                    let fe = self.ex(field);
                    if !matches!(fe.kind, ExprKind::Ident(_)) {
                        return err(at(fe.span), Category::Syntax, "Expected an identifier for field argument");
                    }
                    (self.text(fe).to_string(), self.ex(value))
                }
                _ => (String::new(), ae),
            };
            let o = self.expr(value, None)?;
            self.expect_value(value, &o)?;
            let Some(TypeKind::Slice(elem)) = self.base_kind(o.ty) else {
                return err(at(value.span), Category::TypeMismatch, format!("Indices to 'soa_zip' must be slices, got {}", self.tname(o.ty)));
            };
            if fname == "_" {
                return err(at(value.span), Category::InvalidOp, "Field argument name '_' is not allowed");
            }
            let fname = if fname.is_empty() { format!("_{}", types.len()) } else { fname };
            if names.contains(&fname) {
                return err(at(value.span), Category::Redeclared, format!("Field argument name '{fname}' already exists"));
            }
            names.push(fname);
            types.push(elem);
        }
        // The hint's element, when it matches (upstream `soa_zip_end`).
        let hinted = hint.and_then(|h| {
            let (soa, _) = self.soa_of(h)?;
            if soa.kind != SoaKind::Slice {
                return None;
            }
            let Some(TypeKind::Struct(est)) = self.base_kind(soa.elem) else { return None };
            if est.soa.is_some() || est.fields.len() != types.len() {
                return None;
            }
            // Named arguments must also come in the hint's field order: the columns are laid
            // out in argument order (M7 audit: in another order, the result had each column
            // under the wrong field; upstream's checker accepts that order and its backend
            // then fails an assertion).
            let ok = if first_named {
                names
                    .iter()
                    .zip(&types)
                    .zip(est.fields.iter())
                    .all(|((n, &t), f)| self.out.tt.names.get(f.name) == n.as_str() && self.out.tt.identical(f.ty, t))
            } else {
                est.fields.iter().zip(&types).all(|(f, &t)| self.out.tt.identical(f.ty, t))
            };
            ok.then_some(soa.elem)
        });
        let elem = match hinted {
            Some(el) => el,
            None => {
                let fields: Vec<Field> = names.iter().zip(&types).map(|(n, &t)| Field::plain(self.out.tt.names.intern(n), t)).collect();
                self.out.tt.intern(TypeKind::Struct(StructType { fields: fields.into(), ..Default::default() }))
            }
        };
        let st = self.soa_type(SoaKind::Slice, elem, 0, e.span)?;
        Ok(Operand::value(st, None))
    }

    /// `soa_unzip(s)` (M7, upstream `check_builtin_procedure`): one slice per column of the
    /// `#soa[]` slice `s`.
    pub(super) fn soa_unzip_builtin(&mut self, e: &Expr, callee: &Expr, args: &'a [ExprId]) -> PResult<Operand> {
        let name = self.text(callee).to_string();
        if args.len() != 1 {
            let few = if args.is_empty() { "Too few" } else { "Too many" };
            let close = close_paren(e.span);
            return err(close, Category::ArgCount, format!("{few} arguments for '{name}', expected 1, got {}", args.len()));
        }
        let a = self.ex(args[0]);
        let o = self.expr(a, None)?;
        if !matches!(o.kind, OpKind::Value) {
            return err(at(e.span), Category::TypeMismatch, format!("'{name}' expects an #soa slice"));
        }
        let Some((soa, fields)) = self.soa_of(o.ty).filter(|(s, _)| s.kind == SoaKind::Slice) else {
            return err(at(e.span), Category::TypeMismatch, format!("'{name}' expects an #soa slice, got {}", self.tname(o.ty)));
        };
        let cols = soa.columns(fields.len());
        let mut ts = Vec::with_capacity(cols);
        for f in &fields[..cols] {
            let Some(TypeKind::MultiPointer(ce)) = self.base_kind(f.ty) else { unreachable!("an #soa slice column") };
            ts.push(self.out.tt.slice(ce));
        }
        if ts.len() == 1 {
            return Ok(Operand::value(ts[0], None));
        }
        Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Tuple(ts.into()), addr: false })
    }
}
