//! Expressions over pointers and aggregates (M3B): address-of, dereference, indexing,
//! slicing, selectors (struct fields, enum members), implicit selectors, compound
//! literals, union type assertions, `transmute`, and type expressions in value position.
//!
//! Rules and diagnostic positions follow the official compiler (dev-2026-12,
//! `check_expr.cpp`); the corpus in `tests/odin` checks them differentially.

use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
    pub(super) fn aggr_expr(&mut self, e: &Expr, hint: Option<TypeId>) -> PResult<Operand> {
        match e.kind {
            ExprKind::AddrOf(x) => {
                let xe = self.ex(x);
                let inner = strip_parens(self.file, xe);
                let o = self.expr(xe, None)?;
                self.expect_value(xe, &o)?;
                let compound = matches!(inner.kind, ExprKind::Compound { .. });
                if !o.addr && !compound {
                    if let Some(SymKind::Var { is_param: true, .. }) = self.sym_kind_of(inner) {
                        return err(
                            at(e.span),
                            Category::NotAssignable,
                            format!("Cannot take the pointer address of '{}' which is a procedure parameter", self.text(xe)),
                        );
                    }
                    return err(at(e.span), Category::NotAssignable, format!("Cannot take the pointer address of '{}'", self.text(xe)));
                }
                if let ExprKind::Ident(_) = inner.kind
                    && let Some(s) = self.out.ident(inner.id)
                {
                    self.out.addr_taken.insert(s);
                }
                let t = self.out.tt.pointer(o.ty);
                Ok(Operand::value(t, None))
            }
            ExprKind::Deref(x) => {
                let xe = self.ex(x);
                let o = self.expr(xe, None)?;
                self.expect_value(xe, &o)?;
                match self.base_kind(o.ty) {
                    Some(TypeKind::Pointer(elem)) => Ok(Operand::place(elem)),
                    _ => err(at(xe.span), Category::InvalidOp, format!("Cannot dereference '{}' of type '{}'", self.text(xe), self.tname(o.ty))),
                }
            }
            ExprKind::Index { x, i } => self.index(e, self.ex(x), self.ex(i)),
            ExprKind::Slice { x, lo, hi } => self.slice_expr(e, self.ex(x), lo.map(|l| self.ex(l)), hi.map(|h| self.ex(h))),
            ExprKind::Selector { x, name } => self.selector(e, self.ex(x), name),
            ExprKind::ImplicitSel(name) => {
                let Some(t) = hint.filter(|h| h.core() == Core::Enum) else {
                    return err(at(e.span), Category::TypeMismatch, format!("Cannot determine type for implicit selector expression '.{}'", self.nm(&name)));
                };
                self.enum_member(t, &name)
            }
            ExprKind::Compound { ty, elems } => self.compound(e, ty, self.ls(elems), hint),
            ExprKind::FieldValue { .. } => err(at(e.span), Category::Syntax, "'field = value' is only allowed in a compound literal"),
            ExprKind::TypeAssert { x, ty } => {
                let xe = self.ex(x);
                let o = self.expr(xe, None)?;
                self.expect_value(xe, &o)?;
                if o.ty.core() != Core::Union {
                    return err(at(xe.span), Category::InvalidOp, format!("Type assertions are only allowed on unions, got '{}'", self.tname(o.ty)));
                }
                let te = self.ex(ty);
                let t = self.resolve_type(te)?;
                if !self.union_variants(o.ty).contains(&t) {
                    return err(
                        at(te.span),
                        Category::TypeMismatch,
                        format!("Cannot type assert '{}' to '{}' as it is not a variant of that union", self.text(xe), self.tname(t)),
                    );
                }
                Ok(Operand::value(t, None))
            }
            ExprKind::Uninit => err(at(e.span), Category::InvalidOp, "'---' is only allowed as the value of a variable declaration"),
            ExprKind::Transmute { ty, x } => {
                let t = self.resolve_type(self.ex(ty))?;
                let xe = self.ex(x);
                let o = self.expr(xe, None)?;
                self.expect_value(xe, &o)?;
                let from = if o.ty.is_untyped() {
                    let dt = self.default_type_of(xe, &o)?;
                    self.convert(xe, &o, dt, "transmute")?;
                    dt
                } else {
                    o.ty
                };
                let (fs, ts) = (self.size_of(from, xe.span)?, self.size_of(t, e.span)?);
                if fs != ts {
                    return err(
                        at(xe.span),
                        Category::TypeMismatch,
                        format!("Cannot transmute '{}' from '{}' ({fs} bytes) to '{}' ({ts} bytes)", self.text(xe), self.tname(from), self.tname(t)),
                    );
                }
                Ok(Operand::value(t, None))
            }
            ExprKind::PointerType(_) | ExprKind::MultiPointerType(_) | ExprKind::ArrayType { .. } | ExprKind::SliceType(_) | ExprKind::TypeLit(_) => {
                let t = self.resolve_type(e)?;
                Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false })
            }
            ExprKind::DistinctType(_) => err(at(e.span), Category::InvalidOp, "'distinct' is only allowed in a type declaration"),
            ExprKind::ProcGroup(_) => err(at(e.span), Category::InvalidOp, "a procedure group is only allowed as a constant declaration"),
            _ => unreachable!("not an aggregate expression"),
        }
    }

    /// An index operand: any integer type; untyped constants become `int`.
    fn index_operand(&mut self, i: &Expr) -> PResult<Option<i128>> {
        let o = self.expr(i, Some(TypeId::int(IntTy::Int)))?;
        self.expect_value(i, &o)?;
        let t = if o.ty.is_untyped() { TypeId::int(IntTy::Int) } else { o.ty };
        if !t.is_integer() {
            return err(at(i.span), Category::TypeMismatch, format!("Index '{}' must be an integer", self.text(i)));
        }
        self.convert(i, &o, t, "index")?;
        let v = match self.out.const_of(i.id) {
            Some(ConstVal::Int(v)) => v.to_i128(),
            _ => None,
        };
        if let Some(v) = v
            && v < 0
        {
            return err(at(i.span), Category::InvalidOp, format!("Index '{v}' cannot be a negative value"));
        }
        Ok(v)
    }

    fn index(&mut self, e: &Expr, x: &Expr, i: &Expr) -> PResult<Operand> {
        let o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        let _ = e;
        let (t, via_ptr) = match self.base_kind(o.ty) {
            Some(TypeKind::Pointer(inner)) if inner.core() == Core::Array => (inner, true),
            _ => (o.ty, false),
        };
        if o.ty == TypeId::UNTYPED_STRING || t.core() == Core::String {
            let iv = self.index_operand(i)?;
            if let (Some(ConstVal::Str(s)), Some(iv)) = (&o.val, iv) {
                if iv as usize >= s.len() {
                    return err(at(i.span), Category::InvalidOp, format!("Index {iv} is out of bounds range 0..<{}", s.len()));
                }
                let b = s[iv as usize] as i128;
                if o.ty.is_untyped() {
                    self.set_final(x, TypeId::STRING, o.val.clone());
                }
                return Ok(Operand::value(TypeId::int(IntTy::U8), Some(ConstVal::Int(BigInt::from_i128(b)))));
            }
            if o.ty.is_untyped() {
                self.set_final(x, TypeId::STRING, o.val.clone());
            }
            return Ok(Operand::value(TypeId::int(IntTy::U8), None));
        }
        match self.base_kind(t) {
            Some(TypeKind::Array { len, elem }) => {
                let iv = self.index_operand(i)?;
                if let Some(iv) = iv
                    && iv as u128 >= len as u128
                {
                    return err(at(i.span), Category::InvalidOp, format!("Index {iv} is out of bounds range 0..<{len}"));
                }
                Ok(Operand { ty: elem, val: None, kind: OpKind::Value, addr: o.addr || via_ptr })
            }
            Some(TypeKind::Slice(elem)) | Some(TypeKind::MultiPointer(elem)) => {
                self.index_operand(i)?;
                Ok(Operand::place(elem))
            }
            _ => err(at(x.span), Category::InvalidOp, format!("Cannot index '{}' of type '{}'", self.text(x), self.tname(o.ty))),
        }
    }

    fn slice_expr(&mut self, e: &Expr, x: &Expr, lo: Option<&Expr>, hi: Option<&Expr>) -> PResult<Operand> {
        let o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        let (t, via_ptr) = match self.base_kind(o.ty) {
            Some(TypeKind::Pointer(inner)) if inner.core() == Core::Array => (inner, true),
            _ => (o.ty, false),
        };
        let mut bounds = [None, None];
        for (k, b) in [lo, hi].into_iter().enumerate() {
            if let Some(b) = b {
                bounds[k] = self.index_operand(b)?;
            }
        }
        if let (Some(l), Some(h)) = (bounds[0], bounds[1])
            && l > h
        {
            return err(at(e.span), Category::InvalidOp, format!("Invalid slice indices: {l} > {h}"));
        }
        if o.ty == TypeId::UNTYPED_STRING || t.core() == Core::String {
            if o.ty.is_untyped() {
                self.set_final(x, TypeId::STRING, o.val.clone());
            }
            if let Some(ConstVal::Str(s)) = &o.val {
                let len = s.len() as i128;
                if bounds.iter().flatten().any(|&b| b > len) {
                    return err(at(e.span), Category::InvalidOp, format!("Slice index out of bounds range 0..={len}"));
                }
            }
            return Ok(Operand::value(TypeId::STRING, None));
        }
        match self.base_kind(t) {
            Some(TypeKind::Array { len, elem }) => {
                if !o.addr && !via_ptr {
                    return err(at(x.span), Category::NotAssignable, format!("Cannot slice array '{}', value is not addressable", self.text(x)));
                }
                if bounds.iter().flatten().any(|&b| b > len as i128) {
                    return err(at(e.span), Category::InvalidOp, format!("Slice index out of bounds range 0..={len}"));
                }
                if let ExprKind::Ident(_) = strip_parens(self.file, x).kind
                    && let Some(s) = self.out.ident(strip_parens(self.file, x).id)
                {
                    self.out.addr_taken.insert(s);
                }
                Ok(Operand::value(self.out.tt.slice(elem), None))
            }
            Some(TypeKind::Slice(elem)) => Ok(Operand::value(self.out.tt.slice(elem), None)),
            Some(TypeKind::MultiPointer(elem)) => {
                if hi.is_some() {
                    Ok(Operand::value(self.out.tt.slice(elem), None))
                } else {
                    Ok(Operand::value(o.ty, None))
                }
            }
            _ => err(at(x.span), Category::InvalidOp, format!("Cannot slice '{}' of type '{}'", self.text(x), self.tname(o.ty))),
        }
    }

    fn enum_member(&mut self, t: TypeId, name: &Name) -> PResult<Operand> {
        let Some(TypeKind::Enum(en)) = self.base_kind(t) else { unreachable!() };
        let fname = self.nm(name);
        let v = self.out.tt.names.lookup(fname).and_then(|s| en.fields.iter().find(|f| f.0 == s)).map(|f| f.1);
        match v {
            Some(v) => Ok(Operand::value(t, Some(ConstVal::Int(BigInt::from_i128(v))))),
            None => err(at(name.span), Category::Undeclared, format!("'{fname}' is not a member of '{}'", self.tname(t))),
        }
    }

    fn selector(&mut self, e: &Expr, x: &Expr, name: Name) -> PResult<Operand> {
        let o = self.expr(x, None)?;
        match o.kind {
            OpKind::TypeExpr(t) if t.core() == Core::Enum => return self.enum_member(t, &name),
            OpKind::TypeExpr(t) => {
                return err(at(name.span), Category::InvalidOp, format!("'{}' is not a declared field or member of type '{}'", self.nm(&name), self.tname(t)));
            }
            _ => self.expect_value(x, &o)?,
        }
        let (st, deref) = match self.base_kind(o.ty) {
            Some(TypeKind::Pointer(inner)) if inner.core() == Core::Struct => (inner, true),
            _ => (o.ty, false),
        };
        let fname = self.nm(&name).to_string();
        match self.struct_field(st, &fname) {
            Some((index, fty)) => {
                self.out.selections.insert(e.id.0, Selection::Field { index, deref });
                Ok(Operand { ty: fty, val: None, kind: OpKind::Value, addr: o.addr || deref })
            }
            // Upstream reports at the start of the selector expression.
            None => err(at(e.span), Category::Undeclared, format!("'{}' of type '{}' has no field '{fname}'", self.text(x), self.tname(o.ty))),
        }
    }

    /// Compound literals: structs, fixed arrays (`[?]T` infers the length), slices and
    /// bit_sets.
    fn compound(&mut self, e: &Expr, ty: Option<ExprId>, elems: &'a [ExprId], hint: Option<TypeId>) -> PResult<Operand> {
        let named: Vec<bool> = elems.iter().map(|&x| matches!(self.ex(x).kind, ExprKind::FieldValue { .. })).collect();
        if named.iter().any(|&n| n) && !named.iter().all(|&n| n) {
            return err(at(e.span), Category::Syntax, "Mixture of 'field = value' and value elements in a literal is not allowed");
        }
        let t = match ty.map(|t| self.ex(t)) {
            Some(te) => match te.kind {
                ExprKind::ArrayType { len: None, elem } => {
                    let et = self.resolve_type(self.ex(elem))?;
                    if named.iter().any(|&n| n) {
                        return err(at(te.span), Category::Unsupported, "'[?]' literals with indexed elements are not supported by Vili");
                    }
                    let t = self.out.tt.array(elems.len() as u64, et);
                    self.out.types[te.id.index()] = t;
                    t
                }
                _ => self.resolve_type(te)?,
            },
            None => match hint {
                Some(h) if !h.is_untyped() && h != TypeId::INVALID => h,
                _ => return err(at(e.span), Category::TypeMismatch, "Cannot determine type for compound literal"),
            },
        };
        match self.base_kind(t) {
            Some(TypeKind::Struct(st)) => {
                if st.raw_union && elems.len() > 1 {
                    return err(at(e.span), Category::InvalidOp, "A '#raw_union' literal may only set one field");
                }
                if named.first().copied().unwrap_or(false) {
                    let mut seen: Vec<u32> = Vec::new();
                    for &el in elems {
                        let ExprKind::FieldValue { field, value } = self.ex(el).kind else { unreachable!() };
                        let fe = self.ex(field);
                        let ExprKind::Ident(fsym) = fe.kind else {
                            return err(at(fe.span), Category::Syntax, "Invalid field name in a structure literal");
                        };
                        let fname = self.sym_str(fsym).to_string();
                        let Some((idx, fty)) = self.struct_field(t, &fname) else {
                            return err(at(fe.span), Category::Undeclared, format!("Unknown field '{fname}' in structure literal"));
                        };
                        if seen.contains(&idx) {
                            return err(at(fe.span), Category::Redeclared, format!("Duplicate field '{fname}' in structure literal"));
                        }
                        seen.push(idx);
                        self.out.field_elems.insert(el.0, idx);
                        let ve = self.ex(value);
                        let vo = self.expr(ve, Some(fty))?;
                        self.expect_value(ve, &vo)?;
                        self.convert(ve, &vo, fty, "structure literal")?;
                    }
                } else {
                    let nf = st.fields.len();
                    if elems.len() > nf {
                        return err(
                            at(self.ex(elems[nf]).span),
                            Category::ArgCount,
                            format!("Too many values in structure literal, expected {nf}, got {}", elems.len()),
                        );
                    }
                    if !elems.is_empty() && elems.len() < nf {
                        return err(at(e.span), Category::ArgCount, format!("Too few values in structure literal, expected {nf}, got {}", elems.len()));
                    }
                    for (k, &el) in elems.iter().enumerate() {
                        let fty = st.fields[k].ty;
                        self.out.field_elems.insert(el.0, k as u32);
                        let ve = self.ex(el);
                        let vo = self.expr(ve, Some(fty))?;
                        self.expect_value(ve, &vo)?;
                        self.convert(ve, &vo, fty, "structure literal")?;
                    }
                }
                Ok(Operand::value(t, None))
            }
            Some(TypeKind::Array { len, elem }) => {
                if named.first().copied().unwrap_or(false) {
                    let mut seen: Vec<i128> = Vec::new();
                    for &el in elems {
                        let ExprKind::FieldValue { field, value } = self.ex(el).kind else { unreachable!() };
                        let fe = self.ex(field);
                        let Some(idx) = self.index_operand(fe)? else {
                            return err(at(fe.span), Category::TypeMismatch, "Array literal indices must be constant integers");
                        };
                        if idx as u128 >= len as u128 {
                            return err(at(fe.span), Category::InvalidOp, format!("Index {idx} is out of bounds (0..<{len}) for array literal"));
                        }
                        if seen.contains(&idx) {
                            return err(at(fe.span), Category::Redeclared, format!("Duplicate index {idx} in array literal"));
                        }
                        seen.push(idx);
                        self.out.field_elems.insert(el.0, idx as u32);
                        let ve = self.ex(value);
                        let vo = self.expr(ve, Some(elem))?;
                        self.expect_value(ve, &vo)?;
                        self.convert(ve, &vo, elem, "array literal")?;
                    }
                } else {
                    if elems.len() as u64 > len {
                        return err(
                            at(self.ex(elems[len as usize]).span),
                            Category::InvalidOp,
                            format!("Index {len} is out of bounds (0..<{len}) for array literal"),
                        );
                    }
                    for &el in elems {
                        let ve = self.ex(el);
                        let vo = self.expr(ve, Some(elem))?;
                        self.expect_value(ve, &vo)?;
                        self.convert(ve, &vo, elem, "array literal")?;
                    }
                }
                Ok(Operand::value(t, None))
            }
            Some(TypeKind::Slice(elem)) => {
                if named.first().copied().unwrap_or(false) {
                    return err(at(e.span), Category::Unsupported, "slice literals with indexed elements are not supported by Vili");
                }
                for &el in elems {
                    let ve = self.ex(el);
                    let vo = self.expr(ve, Some(elem))?;
                    self.expect_value(ve, &vo)?;
                    self.convert(ve, &vo, elem, "slice literal")?;
                }
                Ok(Operand::value(t, None))
            }
            Some(TypeKind::BitSet { elem, lo, hi, .. }) => {
                if named.first().copied().unwrap_or(false) {
                    return err(at(e.span), Category::Syntax, "'field = value' is not allowed in a bit_set literal");
                }
                let mut mask: Option<u64> = Some(0);
                for &el in elems {
                    let ve = self.ex(el);
                    let vo = self.expr(ve, Some(elem))?;
                    self.expect_value(ve, &vo)?;
                    self.convert(ve, &vo, elem, "bit_set literal")?;
                    match self.out.const_of(ve.id) {
                        Some(ConstVal::Int(v)) => {
                            let v = v.to_i128().unwrap_or(i128::MAX);
                            if v < lo as i128 || v > hi as i128 {
                                return err(at(ve.span), Category::InvalidOp, format!("Bit field value out of bounds, {v} not in the range {lo}..={hi}"));
                            }
                            mask = mask.map(|m| m | 1u64 << (v - lo as i128));
                        }
                        _ => mask = None,
                    }
                }
                Ok(Operand::value(t, mask.map(|m| ConstVal::Int(BigInt::from_i128(m as i128)))))
            }
            _ => err(at(e.span), Category::TypeMismatch, format!("Invalid type '{}' for a compound literal", self.tname(t))),
        }
    }
}
