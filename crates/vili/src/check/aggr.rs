//! Expressions over pointers and aggregates (M3B): address-of, dereference, indexing,
//! slicing, selectors (struct fields, enum members), implicit selectors, compound
//! literals, union type assertions, `transmute`, and type expressions in value position.
//!
//! Rules and diagnostic positions follow the official compiler (dev-2026-12,
//! `check_expr.cpp`); the corpus in `tests/odin` checks them differentially.

use super::*;
use crate::types::TypeKind;

/// Where a field promoted through `using` fields is (see `Checker::using_field`).
#[derive(Clone, Copy, Debug)]
pub(super) enum UsingPath {
    /// At this byte offset within the struct.
    Direct(u64),
    /// At `off` within the struct the pointer at byte `ptr_off` points to.
    Pointer { ptr_off: u64, off: u64 },
}

impl<'a> Checker<'a> {
    /// The variable `e` names (an identifier, or a package member `pkg.name`, M5) has its
    /// address taken: it must live in memory.
    pub(super) fn note_addr_taken(&mut self, e: &Expr) {
        let names_var = matches!(e.kind, ExprKind::Ident(_)) || matches!(e.kind, ExprKind::Selector { .. });
        if names_var && let Some(s) = self.out.ident(e.id) {
            self.out.addr_taken.insert(s);
        }
    }

    pub(super) fn aggr_expr(&mut self, e: &Expr, hint: Option<TypeId>) -> PResult<Operand> {
        match e.kind {
            ExprKind::AddrOf(x) => {
                let xe = self.ex(x);
                let inner = strip_parens(self.file, xe);
                // `&{...}` with a pointer hint: the literal takes the pointed-to type (upstream
                // `check_unary_expr`; M5.5, found by `--check-all` in core:os
                // `kq.kevent(..., &{tv_sec = ..., tv_nsec = ...})`).
                let inner_hint = match (inner.kind, hint.and_then(|h| self.base_kind(h))) {
                    (ExprKind::Compound { ty: None, .. }, Some(TypeKind::Pointer(t))) => Some(t),
                    _ => None,
                };
                let o = self.expr(xe, inner_hint)?;
                self.expect_value(xe, &o)?;
                let compound = matches!(inner.kind, ExprKind::Compound { .. });
                // `&s[i]` (M7.5, upstream `alloc_type_soa_pointer`): an `#soa` pointer, the
                // array's address and the index.
                if self.is_soa_index(inner) {
                    let ExprKind::Index { x: sx, .. } = inner.kind else { unreachable!("an #soa index") };
                    let st = self.out.types[sx.0 as usize];
                    let st = match self.base_kind(st) {
                        Some(TypeKind::Pointer(p)) => p,
                        _ => st,
                    };
                    return Ok(Operand::value(self.out.tt.soa_pointer(st), None));
                }
                if let ExprKind::Ident(_) = inner.kind
                    && let Some(sid) = self.out.ident(inner.id)
                    && let Some(&st) = self.out.soa_ref_vars.get(&sid)
                {
                    return Ok(Operand::value(self.out.tt.soa_pointer(st), None));
                }
                // `&m[k]` (M5, upstream `Addressing_MapIndex`): a pointer to the value, or
                // nil when the key is absent; nothing is inserted.
                if self.is_map_index(inner) {
                    let t = self.out.tt.pointer(o.ty);
                    return Ok(Operand::value(t, None));
                }
                // `&u.(T)` and `&u.?` (M5.5, upstream `Addressing_OptionalOk`): a pointer to the
                // asserted variant within the union (or the `any`'s data), after the same
                // check. An addressable union is pointed into; another value is copied first.
                // Upstream `check_is_not_addressable`: the union must be addressable; an
                // `any`'s data is pointed to whatever the `any` is.
                if let ExprKind::TypeAssert { x: u, .. } | ExprKind::MaybeUnwrap(u) = inner.kind {
                    let ue = self.ex(u);
                    let addressable = self.out.addressable_asserts.contains(&self.out.key(ue.id.0));
                    let ut = self.out.types[ue.id.0 as usize];
                    // Through a pointer (M5.5): the union it points to is addressable.
                    let via_ptr = matches!(self.base_kind(ut), Some(TypeKind::Pointer(i)) if matches!(i.core(), Core::Union | Core::Any));
                    if addressable || via_ptr || ut.core() == Core::Any {
                        if addressable {
                            self.note_addr_taken(strip_parens(self.file, ue));
                        }
                        // A failure reports through `runtime.type_assertion_check_*` at the
                        // `&` (upstream `lb_build_unary_and`).
                        self.record_check_loc(e.id.0, e.span.lo);
                        if self.prog.runtime.is_some() {
                            self.runtime_proc("type_assertion_check_with_context", e.span)?;
                            self.runtime_proc("type_assertion_check_contextless", e.span)?;
                        }
                        let t = self.out.tt.pointer(o.ty);
                        return Ok(Operand::value(t, None));
                    }
                }
                if matches!(self.out.selections.get(&self.out.key(inner.id.0)), Some(Selection::BitField { .. })) {
                    return err(
                        at(e.span),
                        Category::NotAssignable,
                        format!("Cannot take the pointer address of '{}' which is a bit_field's field", self.text(xe)),
                    );
                }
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
                self.note_addr_taken(inner);
                let t = self.out.tt.pointer(o.ty);
                Ok(Operand::value(t, None))
            }
            ExprKind::Deref(x) => {
                let xe = self.ex(x);
                let o = self.expr(xe, None)?;
                self.expect_value(xe, &o)?;
                match self.base_kind(o.ty) {
                    Some(TypeKind::Pointer(elem)) => Ok(Operand::place(elem)),
                    // `p^` of an `#soa` pointer (M7.5): the element, gathered from the columns.
                    Some(TypeKind::SoaPointer(st)) => Ok(Operand::place(self.soa_of(st).expect("an #soa type").0.elem)),
                    _ => err(at(xe.span), Category::InvalidOp, format!("Cannot dereference '{}' of type '{}'", self.text(xe), self.tname(o.ty))),
                }
            }
            ExprKind::Index { x, i } => self.index(e, self.ex(x), self.ex(i)),
            ExprKind::Slice { x, lo, hi } => self.slice_expr(e, self.ex(x), lo.map(|l| self.ex(l)), hi.map(|h| self.ex(h))),
            ExprKind::Selector { x, name } => {
                if let Some(s) = self.package_selector(self.ex(x), &name)? {
                    return self.sym_operand(e, s, self.nm(&name));
                }
                let mut op = self.selector(e, self.ex(x), name, hint)?;
                // A field of a constant struct literal is a constant (M7.5, `constagg`).
                if op.val.is_none()
                    && matches!(op.kind, OpKind::Value)
                    && let Some(&Selection::Field { index, deref: false }) = self.out.selections.get(&self.out.key(e.id.0))
                {
                    self.fold_const_part(e, self.ex(x), index as i128, &mut op)?;
                }
                Ok(op)
            }
            // `x->f` (M7, upstream `check_selector_call_expr`): the procedure-valued field
            // `x.f`, called with `x` (or `x^`, `&x`) first.
            ExprKind::ArrowSel { x, name } => {
                let xe = self.ex(x);
                if self.package_selector(xe, &name)?.is_some() {
                    return err(
                        at(e.span),
                        Category::Unsupported,
                        format!("the selector call '{}' of a package member is not supported by Vili yet", self.text(e)),
                    );
                }
                let o = self.selector(e, xe, name, hint)?;
                let Some(TypeKind::Proc(sig)) = self.base_kind(o.ty).filter(|_| matches!(o.kind, OpKind::Value)) else {
                    return err(
                        at(e.span),
                        Category::TypeMismatch,
                        format!("Selector call expressions expect a procedure type for the call, got '{}'", self.tname(o.ty)),
                    );
                };
                if sig.params.is_empty() {
                    return err(at(e.span), Category::TypeMismatch, "Selector call expressions expect a procedure type for the call with at least 1 parameter");
                }
                Ok(o)
            }
            ExprKind::ArrowArg(x) => {
                let xe = self.ex(x);
                let o = self.expr(xe, None)?;
                self.expect_value(xe, &o)?;
                let Some(pt) = hint else { return Ok(o) };
                // As upstream: `x` if it is assignable, else `x^`, else `&x` (addressable).
                if self.out.tt.identical(o.ty, pt) || self.implicitly(o.ty, pt) {
                    self.out.arrow_args.insert(self.out.key(e.id.0), ArrowArg::Value);
                    return Ok(o);
                }
                if let Some(TypeKind::Pointer(inner)) = self.base_kind(o.ty)
                    && (self.out.tt.identical(inner, pt) || self.implicitly(inner, pt))
                {
                    self.out.arrow_args.insert(self.out.key(e.id.0), ArrowArg::Deref);
                    return Ok(Operand { ty: inner, val: None, kind: OpKind::Value, addr: true });
                }
                let pp = self.out.tt.pointer(o.ty);
                if o.addr && (self.out.tt.identical(pp, pt) || self.implicitly(pp, pt)) {
                    self.note_addr_taken(strip_parens(self.file, xe));
                    self.out.arrow_args.insert(self.out.key(e.id.0), ArrowArg::AddrOf);
                    // The receiver itself: evaluated by address for the callee too.
                    self.out.arrow_args.insert(self.out.key(x.0), ArrowArg::ReceiverByAddr);
                    return Ok(Operand::value(pp, None));
                }
                self.out.arrow_args.insert(self.out.key(e.id.0), ArrowArg::Value);
                Ok(o)
            }
            ExprKind::ImplicitSel(name) => {
                // A union hint (M5, upstream `attempt_implicit_selector_expr`): the member of
                // the one enum variant (searched through nested unions) that declares it.
                if let Some(u) = hint.filter(|h| h.core() == Core::Union) {
                    let mut found = Vec::new();
                    self.implicit_union_candidates(u, &name, &mut found, 0);
                    if let [t] = found[..] {
                        return self.enum_member(t, &name);
                    }
                }
                let Some(t) = hint.filter(|h| h.core() == Core::Enum) else {
                    return err(at(e.span), Category::TypeMismatch, format!("Cannot determine type for implicit selector expression '.{}'", self.nm(&name)));
                };
                self.enum_member(t, &name)
            }
            ExprKind::Compound { ty, elems } => self.compound(e, ty, self.ls(elems), hint),
            ExprKind::FieldValue { .. } => err(at(e.span), Category::Syntax, "'field = value' is only allowed in a compound literal"),
            ExprKind::TypeAssert { x, .. } | ExprKind::MaybeUnwrap(x) => {
                let xe = self.ex(x);
                let o = self.expr(xe, None)?;
                self.expect_value(xe, &o)?;
                // Upstream `check_type_assertion` (M7.5): not of a constant, which includes
                // a union element of a constant aggregate.
                // A union constant is held as its expression (`UC :: U(7)`, M7.5 final audit).
                let union_const = self
                    .out
                    .ident(strip_parens(self.file, xe).id)
                    .is_some_and(|s| matches!(self.out.syms[s].kind, SymKind::ConstExpr { ty, .. } if ty.core() == Core::Union));
                if o.val.is_some() || union_const || self.const_variant_elems.contains(&self.out.key(strip_parens(self.file, xe).id.0)) {
                    return err(at(xe.span), Category::InvalidOp, format!("A type assertion cannot be applied to a constant expression: '{}'", self.text(xe)));
                }
                // Through one pointer to a union or `any` (upstream `type_deref`; M5.5).
                let o = match self.base_kind(o.ty) {
                    Some(TypeKind::Pointer(inner)) if matches!(inner.core(), Core::Union | Core::Any) => {
                        Operand { ty: inner, val: None, kind: OpKind::Value, addr: false }
                    }
                    _ => o,
                };
                if o.addr {
                    self.out.addressable_asserts.insert(self.out.key(xe.id.0));
                }
                let ty = match e.kind {
                    ExprKind::TypeAssert { ty, .. } => Some(ty),
                    _ => None,
                };
                // With the runtime, a failed single-value assertion reports through
                // `runtime.type_assertion_check2_*` at the asserted expression.
                self.record_check_loc(e.id.0, e.span.lo);
                // Upstream adds the handler at every type assertion. Vili adds both variants:
                // the lowering picks one per procedure once it knows whether it has a context.
                if self.prog.runtime.is_some() {
                    self.runtime_proc("type_assertion_check2_with_context", e.span)?;
                    self.runtime_proc("type_assertion_check2_contextless", e.span)?;
                }
                // `x.?` (M5): the only variant of a union (upstream: "Type assertions with .?
                // must have a union type with only one variant").
                let Some(ty) = ty else {
                    let vs = if o.ty.core() == Core::Union { self.union_variants(o.ty) } else { Vec::new() };
                    // With several variants, the hint names one (upstream; M5.5:
                    // `tlsf.ffs(test.v.?)` for a `union{u32, uint}` in tests/core/mem, the
                    // group's candidates giving the hint).
                    if vs.len() > 1
                        && let Some(h) = hint
                        && let Some(&v) = vs.iter().find(|&&v| self.out.tt.identical(v, h))
                    {
                        self.need_type_info(o.ty);
                        self.need_type_info(v);
                        return Ok(Operand::value(v, None));
                    }
                    if vs.len() != 1 {
                        return err(
                            at(xe.span),
                            Category::InvalidOp,
                            format!("Type assertions with .? must have a union type with only one variant, got '{}'", self.tname(o.ty)),
                        );
                    }
                    self.need_type_info(o.ty);
                    self.need_type_info(vs[0]);
                    return Ok(Operand::value(vs[0], None));
                };
                if o.ty.core() == Core::Any {
                    let t = self.resolve_type(self.ex(ty))?;
                    self.need_type_info(t);
                    return Ok(Operand::value(t, None));
                }
                if o.ty.core() != Core::Union {
                    return err(at(xe.span), Category::InvalidOp, format!("Type assertions are only allowed on unions, got '{}'", self.tname(o.ty)));
                }
                let te = self.ex(ty);
                let t = self.resolve_type(te)?;
                // The lowering reads a by-value `.(Type_Info_X)` through the `^Type_Info_X`.
                if let Some(p) = self.variant_shim(o.ty, t) {
                    self.need_type_info(o.ty);
                    self.need_type_info(p);
                    return Ok(Operand::value(t, None));
                }
                if !self.union_variants(o.ty).contains(&t) {
                    return err(
                        at(te.span),
                        Category::TypeMismatch,
                        format!("Cannot type assert '{}' to '{}' as it is not a variant of that union", self.text(xe), self.tname(t)),
                    );
                }
                self.need_type_info(o.ty);
                self.need_type_info(t);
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
                // Upstream `check_transmute`: an integer constant transmuted to an integer type
                // of the same internal byte order stays a constant, reinterpreted in the
                // target's signedness (M5.5: `core:sys/kqueue`). To a `bit_set` it is a
                // constant too (see `const_compound`).
                // M7.5: to a `bit_set` in an expression too (`~transmute(Set)u8(..)`), its
                // bits as an unsigned value.
                let to_set = t.core() == Core::BitSet;
                if let Some(ConstVal::Int(v)) = &o.val
                    && from.native().is_integer()
                    && (t.native().is_integer() || to_set)
                    && from.is_big_endian() == if to_set { self.out.tt.swapped_in_memory(t) } else { t.is_big_endian() }
                {
                    let bits = ts * 8;
                    let m = BigInt::from_u128(1).shl(bits);
                    let mut w = v.divrem(&m).1;
                    if w.is_neg() {
                        w = w.add(&m);
                    }
                    if !to_set && t.native().signed() && w.bits() == bits {
                        w = w.sub(&m);
                    }
                    return Ok(Operand::value(t, Some(ConstVal::Int(w))));
                }
                Ok(Operand::value(t, None))
            }
            ExprKind::PointerType(_) | ExprKind::MultiPointerType(_) | ExprKind::ArrayType { .. } | ExprKind::SliceType(_) | ExprKind::TypeLit(_) => {
                let t = self.resolve_type(e)?;
                Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false })
            }
            ExprKind::DistinctType(_) => err(at(e.span), Category::InvalidOp, "'distinct' is only allowed in a type declaration"),
            ExprKind::ProcGroup(_) => err(at(e.span), Category::InvalidOp, "a procedure group is only allowed as a constant declaration"),
            ExprKind::TypeidType(None) => Ok(Operand { ty: TypeId::TYPEID, val: None, kind: OpKind::TypeExpr(TypeId::TYPEID), addr: false }),
            // `$N` / `$T` in an instance: its binding (a constant or a type).
            // Anything else (an ordinary variable) is refused as upstream does.
            ExprKind::PolyType { name, .. } => match self.lookup(name.sym) {
                Some(s) if matches!(self.out.syms[s].kind, SymKind::Const { .. } | SymKind::TypeName(_)) => self.sym_operand(e, s, self.nm(&name)),
                Some(_) => err(at(e.span), Category::TypeMismatch, format!("'{}' is not a type", self.text(e))),
                None => err(at(e.span), Category::Unsupported, format!("'{}' is not supported by Vili yet", self.text(e))),
            },
            ExprKind::Proc(i) => {
                let lit = &self.file.procs[i as usize];
                if lit.body.is_none() {
                    let t = self.resolve_type(e)?;
                    return Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false });
                }
                // Checked once: an argument of a procedure group is described for each
                // candidate and then checked again (M5); the literal is one procedure.
                if let Some(&pid) = self.out.proc_lits.get(&self.out.key(e.id.0)) {
                    return Ok(Operand::value(self.out.procs[pid].ty, None));
                }
                let pid = self.proc_literal(None, i, lit, false)?;
                self.out.proc_lits.insert(self.out.key(e.id.0), pid);
                Ok(Operand::value(self.out.procs[pid].ty, None))
            }
            ExprKind::DynArrayType(_) | ExprKind::FixedDynArrayType { .. } | ExprKind::MapType { .. } | ExprKind::TypeDirective { .. } => {
                let t = self.resolve_type(e)?;
                Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false })
            }
            ExprKind::OrReturn(x) => self.or_return(e, x, hint),
            ExprKind::OrElse { x, y } => self.or_else(e, x, y, hint),
            ExprKind::OrBranch { x, is_continue, label } => self.or_branch(e, x, is_continue, label),
            _ => err(at(e.span), Category::Unsupported, format!("'{}' is not supported by Vili yet", self.text(e))),
        }
    }

    /// An index operand: any integer type; untyped constants become `int`.
    fn index_operand_signed(&mut self, i: &Expr) -> PResult<()> {
        let o = self.expr(i, Some(TypeId::int(IntTy::Int)))?;
        self.expect_value(i, &o)?;
        let t = if o.ty.is_untyped() { TypeId::int(IntTy::Int) } else { o.ty };
        // An integer (endian-specific included, M5.5) or an enum value (upstream
        // `check_index_value`, M5).
        if !(t.is_integer() || matches!(t.core(), Core::Enum | Core::EndianInt(..))) {
            return err(at(i.span), Category::TypeMismatch, format!("Index '{}' must be an integer", self.text(i)));
        }
        self.convert(i, &o, t, "index")
    }

    /// A constant index of an array literal element, relative to the first element (for an
    /// enumerated array, `index` is its enum type and smallest value).
    fn literal_index(&mut self, i: &Expr, index: Option<(TypeId, i128)>) -> PResult<i128> {
        let Some((et, min)) = index else {
            // Literal indices are not bounds checks: never skipped.
            return match self.index_operand_in(i, true)? {
                Some(v) => Ok(v),
                None => err(at(i.span), Category::TypeMismatch, "Array literal indices must be constant integers"),
            };
        };
        let o = self.expr(i, Some(et))?;
        self.expect_value(i, &o)?;
        self.convert(i, &o, et, "enumerated array literal")?;
        match self.out.const_of(i.id) {
            Some(ConstVal::Int(v)) if self.out.tt.identical(o.ty, et) || o.ty.is_untyped() => Ok(v.to_i128().unwrap_or(i128::MAX) - min),
            _ => err(at(i.span), Category::TypeMismatch, format!("Expected a constant enum of type '{}' as an array field", self.tname(et))),
        }
    }

    /// The index's constant value, if it is one that is range-checked: upstream
    /// (`check_index_value`) skips the constant checks under `#no_bounds_check` unless the
    /// indexed operand is itself constant (`const_indexable`), and so does this (M6.5).
    fn index_operand(&mut self, i: &Expr) -> PResult<Option<i128>> {
        self.index_operand_in(i, false)
    }

    fn index_operand_in(&mut self, i: &Expr, const_indexable: bool) -> PResult<Option<i128>> {
        let o = self.expr(i, Some(TypeId::int(IntTy::Int)))?;
        self.expect_value(i, &o)?;
        let t = if o.ty.is_untyped() { TypeId::int(IntTy::Int) } else { o.ty };
        // An integer (endian-specific included, M5.5) or an enum value (upstream
        // `check_index_value`, M5).
        if !(t.is_integer() || matches!(t.core(), Core::Enum | Core::EndianInt(..))) {
            return err(at(i.span), Category::TypeMismatch, format!("Index '{}' must be an integer", self.text(i)));
        }
        self.convert(i, &o, t, "index")?;
        let v = match self.out.const_of(i.id) {
            Some(ConstVal::Int(v)) if !self.no_bc || const_indexable => v.to_i128(),
            _ => None,
        };
        if let Some(v) = v
            && v < 0
        {
            return err(at(i.span), Category::InvalidOp, format!("Index '{v}' cannot be a negative value"));
        }
        Ok(v)
    }

    /// The `#raw_union` structs on the path to field `name` reached through the `using`
    /// fields of struct `t` (breadth first, as the lookup; a bit_field's fields included).
    fn using_raw_unions(&self, t: TypeId, name: &str) -> Vec<TypeId> {
        let sym = self.out.tt.names.lookup(name);
        let mut level: Vec<(TypeId, Vec<TypeId>)> = vec![(t, Vec::new())];
        for _ in 0..super::limits::MAX_USING_DEPTH {
            let mut next = Vec::new();
            for (st, path) in level {
                let Some(TypeKind::Struct(s)) = self.base_kind(st) else { continue };
                let mut path = path;
                if s.raw_union && st != t {
                    path.push(st);
                }
                if st != t && s.fields.iter().any(|f| Some(f.name) == sym) {
                    return path;
                }
                for f in s.fields.iter().filter(|f| f.using) {
                    match self.base_kind(f.ty) {
                        Some(TypeKind::Struct(_)) => next.push((f.ty, path.clone())),
                        Some(TypeKind::BitField(bf)) if bf.fields.iter().any(|m| Some(m.name) == sym) => return path,
                        _ => {}
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            level = next;
        }
        Vec::new()
    }

    /// Field `name` of a `using` bit_field field of the struct `st`, directly or through
    /// `using` struct fields (M7: core:rexcode/isa/arm32 `Operand`): that field's offset, its
    /// bit_field type and the field's index.
    fn using_bit_field(&mut self, st: TypeId, name: &str, span: Span) -> PResult<Option<(u64, TypeId, u32)>> {
        self.using_bit_field_in(st, name, span, 0)
    }

    fn using_bit_field_in(&mut self, st: TypeId, name: &str, span: Span, depth: u32) -> PResult<Option<(u64, TypeId, u32)>> {
        let Some(TypeKind::Struct(s)) = self.base_kind(st) else { return Ok(None) };
        if depth > super::limits::MAX_USING_DEPTH {
            return Ok(None);
        }
        let sym = self.out.tt.names.lookup(name);
        for (fi, f) in s.fields.iter().enumerate() {
            if !f.using {
                continue;
            }
            let found = match self.base_kind(f.ty) {
                Some(TypeKind::BitField(bf)) => bf.fields.iter().position(|m| Some(m.name) == sym).map(|i| (0, f.ty, i as u32)),
                Some(TypeKind::Struct(_)) => self.using_bit_field_in(f.ty, name, span, depth + 1)?,
                _ => None,
            };
            if let Some((o, bt, i)) = found {
                let offs = self.out.tt.field_offsets(st).map_err(|_| Diag::new(at(span), Category::InvalidOp, "Type is not complete here"))?;
                return Ok(Some((offs[fi] + o, bt, i)));
            }
        }
        Ok(None)
    }

    fn index(&mut self, e: &Expr, x: &Expr, i: &Expr) -> PResult<Operand> {
        let mut r = self.index_of(e, x, i)?;
        // A constant (a string, a constant compound literal, `#load(.., []T)`) takes only a
        // constant index (upstream `check_index_expr`; M7: Vili accepted a variable one).
        let base = strip_parens(self.file, x);
        let constant = self.out.const_of(base.id).is_some()
            || matches!(base.kind, ExprKind::Ident(_) | ExprKind::Selector { .. })
                && self.out.ident(base.id).is_some_and(|s| matches!(self.out.syms[s].kind, SymKind::ConstExpr { .. }));
        if constant && self.out.const_of(strip_parens(self.file, i).id).is_none() {
            return err(at(x.span), Category::InvalidOp, format!("Cannot index a constant '{}' with a variable index", self.text(x)));
        }
        // An element of a constant aggregate is a constant (M7.5, `constagg`).
        if r.val.is_none()
            && let Some(ConstVal::Int(iv)) = self.out.const_of(strip_parens(self.file, i).id)
            && let Some(mut k) = iv.to_i128()
        {
            if let Some(TypeKind::EnumArray { min, .. }) = self.base_kind(self.out.ty(x.id)) {
                k -= min;
            }
            self.fold_const_part(e, x, k, &mut r)?;
        }
        Ok(r)
    }

    fn index_of(&mut self, e: &Expr, x: &Expr, i: &Expr) -> PResult<Operand> {
        // Upstream reports a failed bounds check at the index operand (`ast_token`).
        self.record_check_loc(i.id.0, i.span.lo);
        let o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        // `p[j]` of an `#soa` pointer to an array element (M7.5, upstream
        // `check_index_expr` on `Type_SoaPointer`): lane `j`, in its column.
        if let Some(TypeKind::SoaPointer(st)) = self.base_kind(o.ty)
            && let Some(TypeKind::Array { len, elem }) = self.soa_of(st).and_then(|(s, _)| self.base_kind(s.elem))
        {
            let iv = self.index_operand_in(i, false)?;
            if let Some(iv) = iv
                && iv as u128 >= len as u128
            {
                return err(at(i.span), Category::InvalidOp, format!("Index {iv} is out of bounds range 0..<{len}"));
            }
            return Ok(Operand::place(elem));
        }
        // Upstream indexes through a pointer (`type_deref`).
        let (t, via_ptr) = match self.base_kind(o.ty) {
            // M7 (odin-http `cookies: ^string`): a string too.
            Some(TypeKind::Pointer(inner))
                if matches!(
                    inner.core(),
                    Core::Array
                        | Core::Map
                        | Core::Slice
                        | Core::DynArray
                        | Core::EnumArray
                        | Core::FixedDynArray
                        | Core::String
                        | Core::String16
                        | Core::MultiPointer
                ) || self.soa_of(inner).is_some() =>
            {
                (inner, true)
            }
            _ => (o.ty, false),
        };
        // An `#soa` array (M7): its element, gathered from (and scattered to) the columns;
        // assignable as upstream `Addressing_SoaVariable` (a slice or dynamic array always,
        // `#soa[N]T` when addressable).
        if let Some((soa, _)) = self.soa_of(t) {
            let fixed = soa.kind == crate::types::SoaKind::Fixed;
            // `#soa[dynamic; N]T` holds its columns inline, as `#soa[N]T` (M7.5).
            let inline = fixed || soa.kind == crate::types::SoaKind::FixedDynamic;
            let iv = self.index_operand_in(i, false)?;
            if fixed
                && let Some(iv) = iv
                && iv as u128 >= soa.count as u128
            {
                return err(at(i.span), Category::InvalidOp, format!("Index {iv} is out of bounds range 0..<{}", soa.count));
            }
            return Ok(Operand { ty: soa.elem, val: None, kind: OpKind::Value, addr: !inline || o.addr || via_ptr });
        }
        // `string16` (M5): its `u16` code units, not addressable.
        if t.core() == Core::String16 {
            let iv = self.index_operand_in(i, o.val.is_some())?;
            // A constant index of a constant `string16` is checked against its UTF-16 length
            // (M7, upstream `check_index_value`).
            if let (Some(ConstVal::Str(s)), Some(iv)) = (&o.val, iv) {
                let n = crate::types::utf16_units(s).len();
                if iv as usize >= n {
                    return err(at(i.span), Category::InvalidOp, format!("Index {iv} is out of bounds range 0..<{n}"));
                }
            }
            return Ok(Operand::value(TypeId::int(IntTy::U16), None));
        }
        if o.ty == TypeId::UNTYPED_STRING || t.core() == Core::String {
            let iv = self.index_operand_in(i, o.val.is_some())?;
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
                let iv = self.index_operand_in(i, o.val.is_some())?;
                if let Some(iv) = iv
                    && iv as u128 >= len as u128
                {
                    return err(at(i.span), Category::InvalidOp, format!("Index {iv} is out of bounds range 0..<{len}"));
                }
                Ok(Operand { ty: elem, val: None, kind: OpKind::Value, addr: o.addr || via_ptr })
            }
            // An enumerated array (M5): indexed by its enum type (upstream
            // `check_index_value` with the index type as hint).
            Some(TypeKind::EnumArray { elem, index, min, len, .. }) => {
                let io = self.expr(i, Some(index))?;
                self.expect_value(i, &io)?;
                if !io.ty.is_untyped() && !self.implicitly(io.ty, index) {
                    return err(at(i.span), Category::TypeMismatch, format!("Index '{}' must be an enum of type '{}'", self.text(i), self.tname(index)));
                }
                self.convert(i, &io, index, "index")?;
                if let Some(ConstVal::Int(v)) = self.out.const_of(i.id).cloned()
                    && (!self.no_bc || o.val.is_some())
                    && let Some(v) = v.to_i128()
                    && (v < min || v - min >= len as i128)
                {
                    return err(at(i.span), Category::InvalidOp, format!("Index {v} is out of bounds range {min}..<{}", min + len as i128));
                }
                Ok(Operand { ty: elem, val: None, kind: OpKind::Value, addr: o.addr || via_ptr })
            }
            Some(TypeKind::MultiPointer(elem)) => {
                // Multi-pointers have no bounds: a negative constant index is allowed.
                self.index_operand_signed(i)?;
                Ok(Operand::place(elem))
            }
            // A dynamic array indexes its `data[0:len]` like a slice (M4).
            Some(TypeKind::Slice(elem) | TypeKind::DynArray(elem)) => {
                self.index_operand(i)?;
                Ok(Operand::place(elem))
            }
            // `[dynamic; N]T` (M7): its inline data, checked against `len` at run time only
            // (upstream `check_set_index_data` gives no maximum count); addressable when the
            // array is (upstream: `Addressing_Variable` through a pointer or a variable).
            Some(TypeKind::FixedDynArray { elem, .. }) => {
                self.index_operand(i)?;
                Ok(Operand { ty: elem, val: None, kind: OpKind::Value, addr: o.addr || via_ptr })
            }
            Some(TypeKind::Map { .. }) => self.map_index(e, t, x, i),
            _ => err(at(x.span), Category::InvalidOp, format!("Cannot index '{}' of type '{}'", self.text(x), self.tname(o.ty))),
        }
    }

    fn slice_expr(&mut self, e: &Expr, x: &Expr, lo: Option<&Expr>, hi: Option<&Expr>) -> PResult<Operand> {
        // Upstream reports a failed slice check at the `[` (`se->open`).
        let open = self.open_bracket_after(x.span.hi);
        self.record_check_loc(e.id.0, open);
        let o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        let (t, via_ptr) = match self.base_kind(o.ty) {
            // A pointer to a multi-pointer too (M7, core:compress/deflate; upstream `type_deref`).
            Some(TypeKind::Pointer(inner))
                if matches!(
                    inner.core(),
                    Core::Array | Core::Slice | Core::DynArray | Core::FixedDynArray | Core::String | Core::String16 | Core::MultiPointer
                ) =>
            {
                (inner, true)
            }
            Some(TypeKind::Pointer(inner)) if self.soa_of(inner).is_some() => (inner, true),
            _ => (o.ty, false),
        };
        let mut bounds = [None, None];
        for (k, b) in [lo, hi].into_iter().enumerate() {
            if let Some(b) = b {
                bounds[k] = self.index_operand_in(b, o.val.is_some())?;
            }
        }
        if let (Some(l), Some(h)) = (bounds[0], bounds[1])
            && l > h
        {
            return err(at(e.span), Category::InvalidOp, format!("Invalid slice indices: {l} > {h}"));
        }
        if t.core() == Core::String16 {
            return Ok(Operand::value(t, None));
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
            // Upstream keeps the (possibly named) string type: `Struct_Tag(s)[i:]` is a
            // `Struct_Tag`.
            return Ok(Operand::value(if o.ty.is_untyped() { TypeId::STRING } else { t }, None));
        }
        // Any `#soa` array slices to an `#soa` slice (M7, upstream `check_slice_expr`).
        if let Some((soa, _)) = self.soa_of(t) {
            if matches!(soa.kind, crate::types::SoaKind::Fixed | crate::types::SoaKind::FixedDynamic) {
                if !o.addr && !via_ptr {
                    return err(at(x.span), Category::NotAssignable, format!("Cannot slice array '{}', value is not addressable", self.text(x)));
                }
                if soa.kind == crate::types::SoaKind::Fixed && bounds.iter().flatten().any(|&b| b > soa.count as i128) {
                    return err(at(e.span), Category::InvalidOp, format!("Slice index out of bounds range 0..={}", soa.count));
                }
                self.note_addr_taken(strip_parens(self.file, x));
            }
            let st = if soa.kind == crate::types::SoaKind::Slice { t } else { self.soa_type(crate::types::SoaKind::Slice, soa.elem, 0, x.span)? };
            return Ok(Operand::value(st, None));
        }
        match self.base_kind(t) {
            Some(TypeKind::Array { len, elem }) => {
                if !o.addr && !via_ptr {
                    return err(at(x.span), Category::NotAssignable, format!("Cannot slice array '{}', value is not addressable", self.text(x)));
                }
                if bounds.iter().flatten().any(|&b| b > len as i128) {
                    return err(at(e.span), Category::InvalidOp, format!("Slice index out of bounds range 0..={len}"));
                }
                self.note_addr_taken(strip_parens(self.file, x));
                Ok(Operand::value(self.out.tt.slice(elem), None))
            }
            // Slicing a dynamic array gives a slice of its elements `0..<len` (M4).
            // A slice keeps its (possibly named) type, as upstream does.
            Some(TypeKind::Slice(_)) => Ok(Operand::value(t, None)),
            Some(TypeKind::DynArray(elem)) => Ok(Operand::value(self.out.tt.slice(elem), None)),
            // `[dynamic; N]T` (M7): a slice of its inline elements `lo..<hi` (default `len`);
            // the array must be addressable (upstream `check_slice_expr`).
            Some(TypeKind::FixedDynArray { elem, .. }) => {
                if !o.addr && !via_ptr {
                    return err(
                        at(x.span),
                        Category::NotAssignable,
                        format!("Cannot slice a fixed capacity dynamic array '{}', value is not addressable", self.text(x)),
                    );
                }
                self.note_addr_taken(strip_parens(self.file, x));
                Ok(Operand::value(self.out.tt.slice(elem), None))
            }
            Some(TypeKind::MultiPointer(elem)) => {
                if hi.is_some() {
                    Ok(Operand::value(self.out.tt.slice(elem), None))
                } else {
                    // Through a pointer, the multi-pointer type itself (M7).
                    Ok(Operand::value(t, None))
                }
            }
            _ => err(at(x.span), Category::InvalidOp, format!("Cannot slice '{}' of type '{}'", self.text(x), self.tname(o.ty))),
        }
    }

    /// The variants of union `u` (recursively) that are enums with a member `name`.
    fn implicit_union_candidates(&self, u: TypeId, name: &Name, found: &mut Vec<TypeId>, depth: u32) {
        if depth > super::limits::MAX_USING_DEPTH {
            return;
        }
        let fname = self.nm(name);
        let sym = self.out.tt.names.lookup(fname);
        for vt in self.union_variants(u) {
            match self.base_kind(vt) {
                Some(TypeKind::Enum(en)) => {
                    if sym.is_some_and(|s| en.fields.iter().any(|f| f.0 == s)) {
                        found.push(vt);
                    }
                }
                _ if vt.core() == Core::Union => self.implicit_union_candidates(vt, name, found, depth + 1),
                _ => {}
            }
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

    /// The value of field `index` (named `fname`) of a constant compound literal `x` names, if
    /// that field is given a basic constant (upstream: a selector on a constant compound
    /// value is a constant; M5.5, `core:compress/lzma` `int(LZIP_PROPERTIES.lc)`).
    fn const_field(&self, x: &Expr, index: usize, fname: &str) -> Option<ConstVal> {
        let x = strip_parens(self.file, x);
        let s = self.out.ident(x.id)?;
        let SymKind::ConstExpr { expr, .. } = self.out.syms[s].kind else { return None };
        let lit = strip_parens(self.file, self.ex(expr));
        let ExprKind::Compound { elems, .. } = lit.kind else { return None };
        let elems = self.ls(elems);
        let el = match elems.first().map(|&el| self.ex(el).kind) {
            Some(ExprKind::FieldValue { .. }) => elems.iter().find_map(|&el| match self.ex(el).kind {
                ExprKind::FieldValue { field, value } if self.text(self.ex(field)) == fname => Some(value),
                _ => None,
            })?,
            _ => *elems.get(index)?,
        };
        self.out.const_of(strip_parens(self.file, self.ex(el)).id).cloned()
    }

    /// `x.name` on an array (upstream `lookup_field_with_selection` and `check_selector`):
    /// `x`..`w` / `r`..`a` name the first four elements of an array of at most four; two to
    /// four such letters, not mixing the two sets, make a swizzle, a new array of those
    /// elements (`[n]elem`, or the hint or `x`'s own type when it fits).
    #[allow(clippy::too_many_arguments)]
    fn array_swizzle(
        &mut self,
        e: &Expr,
        x: &Expr,
        o: &Operand,
        name: &Name,
        fname: &str,
        st: TypeId,
        len: u64,
        elem: TypeId,
        deref: bool,
        hint: Option<TypeId>,
    ) -> PResult<Operand> {
        let idx = |c: u8| -> Option<(u8, bool)> {
            let xyzw = b"xyzw".iter().position(|&k| k == c).map(|i| (i as u8, true));
            xyzw.or_else(|| b"rgba".iter().position(|&k| k == c).map(|i| (i as u8, false)))
        };
        let b = fname.as_bytes();
        let no_field = || err(at(e.span), Category::Undeclared, format!("'{}' of type '{}' has no field '{fname}'", self.text(x), self.tname(o.ty)));
        if b.len() == 1 {
            let Some((i, _)) = idx(b[0]) else { return no_field() };
            if len > 4 || u64::from(i) >= len {
                return no_field();
            }
            let esz = self.size_of(elem, e.span)?;
            self.out.selections.insert(self.out.key(e.id.0), Selection::Builtin { off: (u64::from(i) * esz) as u32, deref });
            return Ok(Operand { ty: elem, val: None, kind: OpKind::Value, addr: o.addr || deref });
        }
        let parts: Option<Vec<(u8, bool)>> = b.iter().map(|&c| idx(c)).collect();
        let Some(parts) = parts.filter(|p| (2..=4).contains(&p.len())) else { return no_field() };
        if parts.iter().any(|p| p.1) && parts.iter().any(|p| !p.1) {
            return err(at(e.span), Category::InvalidOp, format!("Mixture of swizzle kinds for field index, got {}", self.text(x)));
        }
        let mut indices = 0u8;
        for (k, &(i, xyzw)) in parts.iter().enumerate() {
            if u64::from(i) >= len {
                let c = if xyzw { b"xyzw"[i as usize] } else { b"rgba"[i as usize] } as char;
                return err(at(name.span), Category::InvalidOp, format!("Swizzle value is out of bounds, got {c}, max count {len}"));
            }
            indices |= i << (2 * k);
        }
        let count = parts.len() as u64;
        let ty = match hint.and_then(|h| self.base_kind(h).map(|k| (h, k))) {
            Some((h, TypeKind::Array { len: hl, elem: he })) if hl == count && he == elem => h,
            _ if count == len => st,
            _ => self.out.tt.array(count, elem),
        };
        self.out.selections.insert(self.out.key(e.id.0), Selection::Swizzle { indices, count: count as u8, deref });
        if o.addr || deref {
            self.out.swizzle_vars.insert(self.out.key(e.id.0));
        }
        Ok(Operand { ty, val: None, kind: OpKind::Value, addr: false })
    }

    fn selector(&mut self, e: &Expr, x: &Expr, name: Name, hint: Option<TypeId>) -> PResult<Operand> {
        let o = self.expr(x, None)?;
        match o.kind {
            OpKind::TypeExpr(t) if t.core() == Core::Enum => return self.enum_member(t, &name),
            // `Set.Member` for `Set :: bit_set[Enum]`: the element's member (upstream
            // `check_selector`; M5.5, found by `--check-all` in core:sys/darwin).
            OpKind::TypeExpr(t)
                if let Some(TypeKind::BitSet { elem, .. }) = self.base_kind(t)
                    && elem.core() == Core::Enum =>
            {
                return self.enum_member(elem, &name);
            }
            // A parameter of a polymorphic record instance, through its type (upstream: the
            // instance's scope holds them; M5.5: `where C.D <= .Both` in `core:sync/chan`).
            OpKind::TypeExpr(t)
                if let Some(b) = self.record_instance_of.get(&t).and_then(|(_, b)| b.iter().find(|(n, _)| *n == name.sym)).map(|(_, b)| b.clone()) =>
            {
                return Ok(match b {
                    super::poly::Binding::Type(bt) => Operand { ty: bt, val: None, kind: OpKind::TypeExpr(bt), addr: false },
                    super::poly::Binding::Const(ct, v) => Operand::value(ct, Some(v)),
                    super::poly::Binding::Agg(..) => unreachable!("a record instance with an aggregate binding"),
                });
            }
            OpKind::TypeExpr(t) => {
                return err(at(name.span), Category::InvalidOp, format!("'{}' is not a declared field or member of type '{}'", self.nm(&name), self.tname(t)));
            }
            _ => self.expect_value(x, &o)?,
        }
        let (st, deref) = match self.base_kind(o.ty) {
            Some(TypeKind::Pointer(inner)) if matches!(inner.core(), Core::Struct | Core::DynArray | Core::Map | Core::Any | Core::Array | Core::BitField) => {
                (inner, true)
            }
            _ => (o.ty, false),
        };
        // A field of the element an `#soa` pointer points to (M7.5): within its column,
        // always assignable. The selection is that of the element's field (`deref` false);
        // the lowering finds the column through the pointer.
        let o = match self.base_kind(st) {
            Some(TypeKind::SoaPointer(s)) => {
                let elem = self.soa_of(s).expect("an #soa type").0.elem;
                self.out.soa_ptr_sels.insert(self.out.key(e.id.0));
                return self.selector_on(e, x, Operand { ty: elem, val: None, kind: OpKind::Value, addr: true }, elem, false, name, hint);
            }
            _ => o,
        };
        self.selector_on(e, x, o, st, deref, name, hint)
    }

    /// The selector `x.name` on the value `o` of `x`, whose fields are those of `st`
    /// (`deref` when `x` is a pointer to it).
    #[allow(clippy::too_many_arguments)]
    fn selector_on(&mut self, e: &Expr, x: &Expr, o: Operand, st: TypeId, deref: bool, name: Name, hint: Option<TypeId>) -> PResult<Operand> {
        let fname = self.nm(&name).to_string();
        // A field of a `bit_field` (M7): assignable when `x` is, never addressable.
        if let Some(TypeKind::BitField(bf)) = self.base_kind(st) {
            let sym = self.out.tt.names.lookup(&fname);
            let Some(index) = bf.fields.iter().position(|f| Some(f.name) == sym) else {
                return err(at(e.span), Category::Undeclared, format!("'{}' of type '{}' has no field '{fname}'", self.text(x), self.tname(o.ty)));
            };
            self.out.selections.insert(self.out.key(e.id.0), Selection::BitField { index: index as u32, deref, off: 0, bt: st });
            return Ok(Operand { ty: bf.fields[index].ty, val: None, kind: OpKind::Value, addr: o.addr || deref });
        }
        if let Some(TypeKind::Array { len, elem }) = self.base_kind(st) {
            return self.array_swizzle(e, x, &o, &name, &fname, st, len, elem, deref, hint);
        }
        if st.core() == Core::Any && matches!(fname.as_str(), "data" | "id") {
            // `Raw_Any{data: rawptr, id: typeid}`.
            let (off, ty) = if fname == "data" { (0, TypeId::RAWPTR) } else { (8, TypeId::TYPEID) };
            self.out.selections.insert(self.out.key(e.id.0), Selection::Builtin { off, deref });
            return Ok(Operand { ty, val: None, kind: OpKind::Value, addr: o.addr || deref });
        }
        if fname == "allocator" && matches!(st.core(), Core::DynArray | Core::Map) {
            // `Raw_Dynamic_Array{data, len, cap, allocator}`, `Raw_Map{data, len, allocator}`.
            let off = if st.core() == Core::DynArray { 24 } else { 16 };
            let at_ = self.runtime_sym("Allocator", name.span)?;
            let SymKind::TypeName(aty) = self.out.syms[at_].kind else { unreachable!("runtime.Allocator is a type") };
            self.out.selections.insert(self.out.key(e.id.0), Selection::Builtin { off, deref });
            return Ok(Operand { ty: aty, val: None, kind: OpKind::Value, addr: o.addr || deref });
        }
        match self.struct_field(st, &fname) {
            // A column of an `#soa` slice or dynamic array (M7, upstream
            // `soa_column_slice_type`): a slice of its `len` elements, not addressable.
            Some((index, fty))
                if let Some((soa, fields)) = self.soa_of(st)
                    && soa.kind != crate::types::SoaKind::Fixed
                    && (index as usize) < soa.columns(fields.len()) =>
            {
                // Inline (`[N]T`) in `#soa[dynamic; N]T` (M7.5).
                let Some(TypeKind::MultiPointer(ct) | TypeKind::Array { elem: ct, .. }) = self.base_kind(fty) else { unreachable!("an #soa column") };
                let sl = self.out.tt.intern(TypeKind::Slice(ct));
                self.out.selections.insert(self.out.key(e.id.0), Selection::SoaColumn { index, deref });
                Ok(Operand::value(sl, None))
            }
            Some((index, fty)) => {
                self.out.selections.insert(self.out.key(e.id.0), Selection::Field { index, deref });
                let val = if deref { None } else { self.const_field(x, index as usize, &fname) };
                Ok(Operand { ty: fty, val, kind: OpKind::Value, addr: o.addr || deref })
            }
            None => {
                if let Some((path, fty)) = self.using_field(st, &fname, e.span)? {
                    // A field of a `using` field: its offset within `st`, or within the
                    // struct a `using` pointer field points to (then always addressable).
                    let (sel, addr) = match path {
                        UsingPath::Direct(off) => (Selection::Builtin { off: off as u32, deref }, o.addr || deref),
                        UsingPath::Pointer { ptr_off, off } => (Selection::UsingPtr { ptr_off: ptr_off as u32, off: off as u32, deref }, true),
                    };
                    self.out.selections.insert(self.out.key(e.id.0), sel);
                    return Ok(Operand { ty: fty, val: None, kind: OpKind::Value, addr });
                }
                // A field of a `using` bit_field field (M7: core:sys/darwin
                // `using _: bit_field u32 {..}`).
                if let Some((off, bt, index)) = self.using_bit_field(st, &fname, e.span)? {
                    self.out.selections.insert(self.out.key(e.id.0), Selection::BitField { index, deref, off: off as u32, bt });
                    let Some(TypeKind::BitField(bf)) = self.base_kind(bt) else { unreachable!("a bit_field") };
                    return Ok(Operand { ty: bf.fields[index as usize].ty, val: None, kind: OpKind::Value, addr: o.addr || deref });
                }
                // Upstream reports at the start of the selector expression.
                err(at(e.span), Category::Undeclared, format!("'{}' of type '{}' has no field '{fname}'", self.text(x), self.tname(o.ty)))
            }
        }
    }

    /// The number of bits of the `bit_field` field `e` selects, if it selects one.
    pub(super) fn bit_field_bits(&self, e: &Expr) -> Option<u8> {
        let e = strip_parens(self.file, e);
        let ExprKind::Selector { .. } = e.kind else { return None };
        let Some(&Selection::BitField { index, bt, .. }) = self.out.selections.get(&self.out.key(e.id.0)) else { return None };
        match self.base_kind(bt) {
            Some(TypeKind::BitField(bf)) => Some(bf.fields[index as usize].bits),
            _ => None,
        }
    }

    /// A constant stored in a `bit_field` field of `bits` bits must fit them (upstream
    /// `check_is_expressible` with `bit_field_bit_size`, M7). Booleans are not checked.
    pub(super) fn bit_field_fits(&mut self, ve: &Expr, vo: &Operand, fty: TypeId, bits: u8) -> PResult<()> {
        let Some(ConstVal::Int(v)) = self.out.const_of(ve.id).cloned().or(vo.val.clone()) else { return Ok(()) };
        if fty.is_boolean() {
            return Ok(());
        }
        let it = if fty.core() == Core::Enum { self.enum_base(fty) } else { fty.native() };
        let signed = it.signed();
        let Some(x) = v.to_i128() else { return Ok(()) };
        let (lo, hi) = if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) };
        if x < lo || x > hi {
            let max = if signed && x < 0 { lo } else { hi };
            return err(
                at(ve.span),
                Category::ConstOverflow,
                format!(
                    "Cannot convert numeric value '{}' to '{}' from '{}' (the maximum value that can be represented with that bit_field's field of '{} | {bits}' is '{max}')",
                    v.to_decimal(),
                    self.tname(fty),
                    self.tname(vo.ty),
                    self.tname(fty)
                ),
            );
        }
        Ok(())
    }

    /// `name` found through the `using` fields of struct `st` (breadth first, as upstream
    /// `lookup_field_with_selection`): where it is, and its type. A `using` field may be a
    /// pointer to a struct (M5); Vili follows at most one such pointer.
    pub(super) fn using_field(&mut self, st: TypeId, name: &str, span: Span) -> PResult<Option<(UsingPath, TypeId)>> {
        // (struct, offset of it: within `st`, or within the pointee of the `using` pointer
        // field at the given offset of `st`)
        let mut level: Vec<(TypeId, u64, Option<u64>)> = vec![(st, 0, None)];
        let mut deeper_pointer = false;
        let incomplete = |_| Diag::new(at(span), Category::InvalidOp, "Type is not complete here");
        while !level.is_empty() {
            let mut next = Vec::new();
            let mut found = None;
            for &(t, base, hop) in &level {
                let Some(TypeKind::Struct(s)) = self.base_kind(t) else { continue };
                self.layout_of(t, span)?;
                let offs = self.out.tt.field_offsets(t).map_err(incomplete)?;
                for (i, f) in s.fields.iter().enumerate() {
                    if !f.using {
                        continue;
                    }
                    let fbase = base + offs[i];
                    // Through a pointer field: the pointee, from offset 0, after a hop.
                    let (ft, fbase, fhop) = match self.base_kind(f.ty) {
                        Some(TypeKind::Pointer(inner)) => {
                            if hop.is_some() {
                                deeper_pointer = true;
                                continue;
                            }
                            (inner, 0, Some(fbase))
                        }
                        _ => (f.ty, fbase, hop),
                    };
                    if let Some((j, fty)) = self.struct_field(ft, name) {
                        self.layout_of(ft, span)?;
                        let inner = self.out.tt.field_offsets(ft).map_err(incomplete)?;
                        let off = fbase + inner[j as usize];
                        if found.is_none() {
                            found = Some((
                                match fhop {
                                    Some(ptr_off) => UsingPath::Pointer { ptr_off, off },
                                    None => UsingPath::Direct(off),
                                },
                                fty,
                            ));
                        }
                    }
                    next.push((ft, fbase, fhop));
                }
            }
            if found.is_some() {
                return Ok(found);
            }
            level = next;
        }
        if deeper_pointer {
            return err(at(span), Category::Unsupported, "fields reached through more than one 'using' pointer field are not supported by Vili yet");
        }
        Ok(None)
    }

    /// Compound literals: structs, fixed arrays (`[?]T` infers the length), slices and
    /// bit_sets.
    /// `any{data, id}` / `any{data = p, id = t}` (M5, upstream `check_compound_literal`):
    /// never constant.
    fn any_literal(&mut self, e: &Expr, t: TypeId, elems: &'a [ExprId], named: &[bool]) -> PResult<Operand> {
        const FIELDS: [(&str, TypeId); 2] = [("data", TypeId::RAWPTR), ("id", TypeId::TYPEID)];
        let mut seen = [false; 2];
        for (k, &el) in elems.iter().enumerate() {
            let (idx, ve) = if named[k] {
                let ExprKind::FieldValue { field, value } = self.ex(el).kind else { unreachable!() };
                let fe = self.ex(field);
                let ExprKind::Ident(fsym) = fe.kind else {
                    return err(at(fe.span), Category::Syntax, format!("Invalid field name '{}' in 'any' literal", self.text(fe)));
                };
                let fname = self.sym_str(fsym).to_string();
                let Some(i) = FIELDS.iter().position(|f| f.0 == fname) else {
                    return err(at(fe.span), Category::Undeclared, format!("Unknown field '{fname}' in 'any' literal"));
                };
                if seen[i] {
                    return err(at(fe.span), Category::Redeclared, format!("Duplicate field '{fname}' in 'any' literal"));
                }
                (i, self.ex(value))
            } else {
                if k >= 2 {
                    return err(at(self.ex(el).span), Category::ArgCount, "Too many values in 'any' literal, expected 2");
                }
                (k, self.ex(el))
            };
            seen[idx] = true;
            self.out.field_elems.insert(self.out.key(el.0), idx as u32);
            let fty = FIELDS[idx].1;
            let vo = self.expr(ve, Some(fty))?;
            self.expect_value_for(ve, &vo, fty)?;
            self.convert(ve, &vo, fty, "'any' literal")?;
        }
        if !elems.is_empty() && !named.first().copied().unwrap_or(false) && elems.len() < 2 {
            return err(at(e.span), Category::ArgCount, format!("Too few values in 'any' literal, expected 2, got {}", elems.len()));
        }
        Ok(Operand::value(t, None))
    }

    /// Whether the literal element `ve` is a call that may give several values.
    fn several_values(&self, ve: &Expr) -> bool {
        let inner = strip_parens(self.file, ve);
        matches!(inner.kind, ExprKind::Call { callee, .. } if self.may_have_several_results(self.ex(callee))) && self.optional_results(inner).is_none()
    }

    /// The number of elements positional literal elements give: a call with several results
    /// one per result (M7.5, R-78). Such a call is checked here, and again by the literal.
    fn positional_count(&mut self, elems: &[ExprId]) -> PResult<u64> {
        let mut n = 0u64;
        for &el in elems {
            let ve = self.ex(el);
            if !matches!(ve.kind, ExprKind::FieldValue { .. })
                && self.several_values(ve)
                && let OpKind::Tuple(ts) = &self.expr(ve, None)?.kind
            {
                n += ts.len() as u64;
                continue;
            }
            n += 1;
        }
        Ok(n)
    }

    /// Check the positional elements of an array-like literal of element type `elem`, with
    /// at most `max` elements: a call with several results gives one element per result
    /// (M7.5, R-78; upstream `check_compound_literal`, tests/internal
    /// test_compound_lit_multi_value). When the literal has such a call, each element's
    /// first index is in `field_elems`, and a call's count in `field_ranges`. Returns the
    /// number of elements.
    fn positional_elems(&mut self, elems: &[ExprId], elem: TypeId, max: Option<u64>, what: &str) -> PResult<u64> {
        let mut k = 0u64;
        let mut starts = Vec::with_capacity(elems.len());
        let mut any_multi = false;
        for &el in elems {
            let ve = self.ex(el);
            if let Some(m) = max
                && k >= m
            {
                return err(at(ve.span), Category::InvalidOp, format!("Index {m} is out of bounds (0..<{m}) for array literal"));
            }
            let several = self.several_values(ve);
            let vo = self.expr(ve, if several { None } else { Some(elem) })?;
            if let OpKind::Tuple(ts) = &vo.kind {
                for &from in ts.iter() {
                    if !(self.out.tt.identical(from, elem) || self.implicitly(from, elem)) {
                        return err(
                            at(ve.span),
                            Category::TypeMismatch,
                            format!("Cannot assign value '{}' of type '{}' to '{}' in {what}", self.text(ve), self.tname(from), self.tname(elem)),
                        );
                    }
                }
                if let Some(m) = max
                    && k + ts.len() as u64 > m
                {
                    return err(at(ve.span), Category::InvalidOp, format!("Index {m} is out of bounds (0..<{m}) for array literal"));
                }
                any_multi = true;
                self.out.multi_elems.insert(self.out.key(el.0));
                self.out.field_ranges.insert(self.out.key(el.0), ts.len() as u32);
                starts.push((el, k));
                k += ts.len() as u64;
                continue;
            }
            self.expect_value_for(ve, &vo, elem)?;
            self.convert(ve, &vo, elem, what)?;
            starts.push((el, k));
            k += 1;
        }
        if any_multi {
            for (el, i) in starts {
                self.out.field_elems.insert(self.out.key(el.0), i as u32);
            }
        }
        Ok(k)
    }

    fn compound(&mut self, e: &Expr, ty: Option<ExprId>, elems: &'a [ExprId], hint: Option<TypeId>) -> PResult<Operand> {
        let named: Vec<bool> = elems.iter().map(|&x| matches!(self.ex(x).kind, ExprKind::FieldValue { .. })).collect();
        if named.iter().any(|&n| n) && !named.iter().all(|&n| n) {
            return err(at(e.span), Category::Syntax, "Mixture of 'field = value' and value elements in a literal is not allowed");
        }
        let t = match ty.map(|t| self.ex(t)) {
            Some(te) => match te.kind {
                ExprKind::ArrayType { len: None, elem } => {
                    let et = self.resolve_type(self.ex(elem))?;
                    // M7 (core:log `Level_Headers`): with indexed elements the length is the
                    // highest index set plus one (upstream `is_to_be_determined_array_count`).
                    // The indices are checked again, with the bounds, by the array literal.
                    let mut n = self.positional_count(elems)?;
                    if named.iter().any(|&n| n) {
                        n = 0;
                        for &el in elems {
                            let ExprKind::FieldValue { field, .. } = self.ex(el).kind else { unreachable!() };
                            let fe = self.ex(field);
                            let hi = match fe.kind {
                                ExprKind::RangeKey { hi, inclusive, .. } => {
                                    let h = self.literal_index(self.ex(hi), None)?;
                                    if inclusive { h } else { h - 1 }
                                }
                                _ => self.literal_index(fe, None)?,
                            };
                            n = n.max((hi + 1).max(0) as u64);
                        }
                    }
                    let t = self.out.tt.array(n, et);
                    self.out.set_ty(te.id, t);
                    t
                }
                _ => self.resolve_type(te)?,
            },
            None => match hint {
                Some(h) if !h.is_untyped() && h != TypeId::INVALID => h,
                _ => return err(at(e.span), Category::TypeMismatch, "Cannot determine type for compound literal"),
            },
        };
        if t.core() == Core::Any {
            return self.any_literal(e, t, elems, &named);
        }
        // `#soa[N]T{..}` (M7.5, upstream `check_compound_literal` for an `#soa` struct): its
        // elements are those of a `[N]T` literal, stored into the columns.
        if let Some((soa, _)) = self.soa_of(t) {
            // `{}` is the zero value of any `#soa` array (M7.5: `return {}, err` in
            // base:runtime `make_soa_dynamic_array_len_cap`).
            if !elems.is_empty() && !matches!(soa.kind, crate::types::SoaKind::Fixed | crate::types::SoaKind::FixedDynamic) {
                return err(at(e.span), Category::Unsupported, "compound literals of #soa slices and dynamic arrays are not supported by Vili yet");
            }
            // `#soa[dynamic; N]T{..}` as `[dynamic; N]T{..}` (M7.5): fewer elements than `N`.
            let at_ = if soa.kind == crate::types::SoaKind::FixedDynamic {
                self.out.tt.intern(TypeKind::FixedDynArray { cap: soa.count, elem: soa.elem })
            } else {
                self.out.tt.array(soa.count, soa.elem)
            };
            self.compound(e, None, elems, Some(at_))?;
            return Ok(Operand::value(t, None));
        }
        match self.base_kind(t) {
            // `bit_field` literals (M7, upstream `check_compound_literal`): `field = value`
            // elements only, each value range-checked against the field's bits.
            Some(TypeKind::BitField(bf)) => {
                if elems.is_empty() {
                    return Ok(Operand::value(t, None));
                }
                if !named[0] {
                    return err(
                        at(e.span),
                        Category::InvalidOp,
                        format!("{} ('bit_field') compound literals are only allowed to contain 'field = value' elements", self.tname(t)),
                    );
                }
                let mut seen: Vec<u32> = Vec::new();
                for &el in elems {
                    let ExprKind::FieldValue { field, value } = self.ex(el).kind else { unreachable!() };
                    let fe = self.ex(field);
                    let ExprKind::Ident(fsym) = fe.kind else {
                        return err(at(fe.span), Category::Syntax, "Invalid field name in a structure literal");
                    };
                    let fname = self.sym_str(fsym).to_string();
                    let sym = self.out.tt.names.lookup(&fname);
                    let Some(idx) = bf.fields.iter().position(|f| Some(f.name) == sym) else {
                        return err(at(fe.span), Category::Undeclared, format!("Unknown field '{fname}' in structure literal"));
                    };
                    let idx = idx as u32;
                    if seen.contains(&idx) {
                        return err(at(fe.span), Category::Redeclared, format!("Duplicate field '{fname}' in structure literal"));
                    }
                    seen.push(idx);
                    self.out.field_elems.insert(self.out.key(el.0), idx);
                    let m = &bf.fields[idx as usize];
                    let (fty, bits) = (m.ty, m.bits);
                    let ve = self.ex(value);
                    let vo = self.expr(ve, Some(fty))?;
                    self.expect_value_for(ve, &vo, fty)?;
                    self.convert(ve, &vo, fty, "structure literal")?;
                    self.bit_field_fits(ve, &vo, fty, bits)?;
                }
                Ok(Operand::value(t, None))
            }
            Some(TypeKind::Struct(st)) => {
                if st.raw_union && elems.len() > 1 {
                    return err(at(e.span), Category::InvalidOp, "A '#raw_union' literal may only set one field");
                }
                if named.first().copied().unwrap_or(false) {
                    let mut seen: Vec<u32> = Vec::new();
                    let mut promoted = Vec::new();
                    // Upstream `check_compound_literal_field_values` (M7): a field reached
                    // through `using` marks every field of each `#raw_union` on its path as
                    // initialized by it; naming one of those later is an error.
                    let mut through_raw_union: FxHashMap<String, String> = FxHashMap::default();
                    for &el in elems {
                        let ExprKind::FieldValue { field, value } = self.ex(el).kind else { unreachable!() };
                        let fe = self.ex(field);
                        let ExprKind::Ident(fsym) = fe.kind else {
                            return err(at(fe.span), Category::Syntax, "Invalid field name in a structure literal");
                        };
                        let fname = self.sym_str(fsym).to_string();
                        if let Some(by) = through_raw_union.get(&fname) {
                            return err(
                                at(fe.span),
                                Category::Redeclared,
                                format!("Field '{fname}' is already initialized due to a previously assigned struct #raw_union field '{by}'"),
                            );
                        }
                        if self.struct_field(t, &fname).is_none() {
                            for ru in self.using_raw_unions(t, &fname) {
                                let Some(TypeKind::Struct(s)) = self.base_kind(ru) else { continue };
                                for f in s.fields.iter() {
                                    through_raw_union.insert(self.out.tt.names.get(f.name).to_string(), fname.clone());
                                }
                            }
                        }
                        let Some((idx, fty)) = self.struct_field(t, &fname) else {
                            // A field reached through `using` fields (M5.5 hardening,
                            // upstream test 3973_valid): stored at its offset.
                            if let Some((path, fty)) = self.using_field(t, &fname, fe.span)? {
                                let UsingPath::Direct(off) = path else {
                                    return err(
                                        at(fe.span),
                                        Category::InvalidOp,
                                        format!("Cannot assign to the nested anonymous indirect field '{fname}' in a structure literal"),
                                    );
                                };
                                if promoted.contains(&fsym) {
                                    return err(at(fe.span), Category::Redeclared, format!("Duplicate or reused field '{fname}' in structure literal"));
                                }
                                promoted.push(fsym);
                                self.out.promoted_elems.insert(self.out.key(el.0), (off, fty));
                                let ve = self.ex(value);
                                let vo = self.expr(ve, Some(fty))?;
                                self.expect_value_for(ve, &vo, fty)?;
                                self.convert(ve, &vo, fty, "structure literal")?;
                                continue;
                            }
                            if let Some((off, bt, index)) = self.using_bit_field(t, &fname, fe.span)? {
                                if promoted.contains(&fsym) {
                                    return err(at(fe.span), Category::Redeclared, format!("Duplicate or reused field '{fname}' in structure literal"));
                                }
                                promoted.push(fsym);
                                self.out.promoted_bits.insert(self.out.key(el.0), (off, bt, index));
                                let Some(TypeKind::BitField(bf)) = self.base_kind(bt) else { unreachable!("a bit_field") };
                                let (fty, bits) = (bf.fields[index as usize].ty, bf.fields[index as usize].bits);
                                let ve = self.ex(value);
                                let vo = self.expr(ve, Some(fty))?;
                                self.expect_value_for(ve, &vo, fty)?;
                                self.convert(ve, &vo, fty, "structure literal")?;
                                self.bit_field_fits(ve, &vo, fty, bits)?;
                                continue;
                            }
                            return err(at(fe.span), Category::Undeclared, format!("Unknown field '{fname}' in structure literal"));
                        };
                        if seen.contains(&idx) {
                            return err(at(fe.span), Category::Redeclared, format!("Duplicate field '{fname}' in structure literal"));
                        }
                        seen.push(idx);
                        self.out.field_elems.insert(self.out.key(el.0), idx);
                        let ve = self.ex(value);
                        let vo = self.expr(ve, Some(fty))?;
                        self.expect_value_for(ve, &vo, fty)?;
                        self.convert(ve, &vo, fty, "structure literal")?;
                    }
                    // `#all_or_none` (upstream `check_compound_literal`, M5).
                    if st.all_or_none && !elems.is_empty() {
                        let missing: Vec<String> = (0..st.fields.len() as u32)
                            .filter(|i| !seen.contains(i))
                            .map(|i| self.out.tt.names.get(st.fields[i as usize].name).to_string())
                            .filter(|n| !n.is_empty() && n != "_")
                            .collect();
                        if !missing.is_empty() {
                            // Reported at the last element, as upstream.
                            return err(
                                at(self.ex(*elems.last().unwrap()).span),
                                Category::InvalidOp,
                                format!(
                                    "All or none of the fields must be assigned to a struct with '#all_or_none' applied, missing fields: {}",
                                    missing.join(", ")
                                ),
                            );
                        }
                    }
                } else {
                    // A call with several results fills as many fields (M5.5 hardening,
                    // upstream test 6853): `field_elems` holds its first field.
                    let nf = st.fields.len();
                    let too_many = |l: &Self, at_el: ExprId, got: usize| -> PResult<Operand> {
                        err(at(l.ex(at_el).span), Category::ArgCount, format!("Too many values in structure literal, expected {nf}, got {got}"))
                    };
                    let mut k = 0usize;
                    for (i, &el) in elems.iter().enumerate() {
                        if k >= nf {
                            return too_many(self, el, k + elems.len() - i);
                        }
                        let fty = st.fields[k].ty;
                        self.out.field_elems.insert(self.out.key(el.0), k as u32);
                        let ve = self.ex(el);
                        let inner = strip_parens(self.file, ve);
                        let several = matches!(inner.kind, ExprKind::Call { callee, .. } if self.may_have_several_results(self.ex(callee)))
                            && self.optional_results(inner).is_none();
                        let vo = self.expr(ve, if several { None } else { Some(fty) })?;
                        if let OpKind::Tuple(ts) = &vo.kind {
                            if k + ts.len() > nf {
                                return err(
                                    at(ve.span),
                                    Category::ArgCount,
                                    format!("Expansion overflows structure literal, expected {nf}, got {}", k + ts.len() + elems.len() - i - 1),
                                );
                            }
                            for (j, &from) in ts.iter().enumerate() {
                                let to = st.fields[k + j].ty;
                                if to.core() == Core::Any && from.core() != Core::Any {
                                    return err(
                                        at(ve.span),
                                        Category::Unsupported,
                                        "a call with several results filling 'any' fields is not supported by Vili yet",
                                    );
                                }
                                if !(from == to || self.out.tt.identical(from, to) || self.implicitly(from, to)) {
                                    return err(
                                        at(ve.span),
                                        Category::TypeMismatch,
                                        format!(
                                            "Cannot assign value '{}' of type '{}' to '{}' in a structure literal",
                                            self.text(ve),
                                            self.tname(from),
                                            self.tname(to)
                                        ),
                                    );
                                }
                            }
                            self.out.multi_elems.insert(self.out.key(el.0));
                            k += ts.len();
                            continue;
                        }
                        self.expect_value_for(ve, &vo, fty)?;
                        self.convert(ve, &vo, fty, "structure literal")?;
                        k += 1;
                    }
                    if !elems.is_empty() && k < nf {
                        // At the closing brace, as upstream (`cl->close`).
                        let close = Span::new(e.span.hi as usize - 1, e.span.hi as usize);
                        return err(at(close), Category::ArgCount, format!("Too few values in structure literal, expected {nf}, got {k}"));
                    }
                }
                Ok(Operand::value(t, None))
            }
            Some(
                k @ (TypeKind::Array { .. } | TypeKind::Simd { .. } | TypeKind::EnumArray { .. } | TypeKind::FixedDynArray { .. } | TypeKind::DynArray(_)),
            ) => {
                // M5: enumerated arrays (`[Enum]T{.A = x}`) index by enum value minus the
                // smallest one; `lo..=hi = v` / `lo..<hi = v` set a range of elements.
                // M7: a `[dynamic; N]T` literal holds at most `N` elements, any number of them
                // (its `len` is the highest index set plus one).
                let (len, elem, index) = match k {
                    TypeKind::Array { len, elem } | TypeKind::Simd { len, elem } | TypeKind::FixedDynArray { cap: len, elem } => (len, elem, None),
                    TypeKind::EnumArray { len, elem, index, min, .. } => (len, elem, Some((index, min))),
                    // M7: `[dynamic]T{...}` (`#+feature dynamic-literals`), any length.
                    TypeKind::DynArray(elem) => (u64::MAX, elem, None),
                    _ => unreachable!(),
                };
                let dynamic = matches!(k, TypeKind::DynArray(_)) && !elems.is_empty();
                if dynamic {
                    self.dynamic_literal_allowed(e)?;
                }
                if named.first().copied().unwrap_or(false) {
                    let mut seen: Vec<(i128, i128)> = Vec::new();
                    for &el in elems {
                        let ExprKind::FieldValue { field, value } = self.ex(el).kind else { unreachable!() };
                        let fe = self.ex(field);
                        let (lo, hi) = match fe.kind {
                            ExprKind::RangeKey { lo, hi, inclusive } => {
                                let (le, he) = (self.ex(lo), self.ex(hi));
                                let (a, b) = (self.literal_index(le, index)?, self.literal_index(he, index)?);
                                (a, if inclusive { b } else { b - 1 })
                            }
                            _ => {
                                let a = self.literal_index(fe, index)?;
                                (a, a)
                            }
                        };
                        if lo < 0 || hi as u128 >= len as u128 || hi < lo {
                            let shown = if lo < 0 || lo as u128 >= len as u128 { lo } else { hi };
                            let what = if matches!(k, TypeKind::FixedDynArray { .. }) { "fixed capacity dynamic array literal" } else { "array literal" };
                            return err(at(fe.span), Category::InvalidOp, format!("Index {shown} is out of bounds (0..<{len}) for {what}"));
                        }
                        if seen.iter().any(|&(a, b)| a <= hi && lo <= b) {
                            return err(
                                at(fe.span),
                                Category::Redeclared,
                                if lo == hi {
                                    format!("Duplicate index {lo} in array literal")
                                } else {
                                    format!("Overlapping field range index {} for array literal", self.text(fe))
                                },
                            );
                        }
                        seen.push((lo, hi));
                        self.out.field_elems.insert(self.out.key(el.0), lo as u32);
                        if hi > lo {
                            self.out.field_ranges.insert(self.out.key(el.0), (hi - lo + 1) as u32);
                        }
                        let ve = self.ex(value);
                        let vo = self.expr(ve, Some(elem))?;
                        self.expect_value_for(ve, &vo, elem)?;
                        self.convert(ve, &vo, elem, "array literal")?;
                    }
                    // Every enum case must be set unless the literal is `#partial` (M7, R-78;
                    // upstream `check_compound_literal`).
                    if let Some((ix, min)) = index
                        && !self.file.partial_lits.contains(&e.id)
                    {
                        let cases: Vec<(Sym, i128)> = match self.base_kind(ix) {
                            Some(TypeKind::Enum(en)) => en.fields.to_vec(),
                            _ => Vec::new(),
                        };
                        let unhandled: Vec<String> = cases
                            .iter()
                            .filter(|&&(_, v)| {
                                let k = v - min;
                                !seen.iter().any(|&(a, b)| a <= k && k <= b)
                            })
                            .map(|&(n, _)| self.out.tt.names.get(n).to_string())
                            .collect();
                        match unhandled.as_slice() {
                            [] => {}
                            [one] => return err(at(e.span), Category::InvalidOp, format!("Unhandled enumerated array case: {one}")),
                            many => return err(at(e.span), Category::InvalidOp, format!("Unhandled enumerated array cases: {}", many.join(", "))),
                        }
                    }
                } else {
                    if elems.len() as u64 > len && matches!(k, TypeKind::FixedDynArray { .. }) {
                        // Upstream reports the element and, first by position, the literal.
                        return err(
                            at(e.span),
                            Category::InvalidOp,
                            format!("Expected a maximum of {len} values for this fixed capacity dynamic array, got {}", elems.len()),
                        );
                    }
                    // Positional elements must fill a fixed array; an enumerated array takes
                    // only `field = value` elements (M5.5 final audit: both were accepted;
                    // upstream `check_compound_literal`, at the literal).
                    if index.is_some() && !elems.is_empty() {
                        let msg = if (elems.len() as u64) < len {
                            format!("Expected {len} values for this enumerated array literal, got {}", elems.len())
                        } else {
                            "Enumerated array literals must only have 'field = value' elements, bare elements are not allowed".to_string()
                        };
                        return err(at(e.span), Category::InvalidOp, msg);
                    }
                    let n = self.positional_elems(elems, elem, Some(len), "array literal")?;
                    if matches!(k, TypeKind::Array { .. }) && !elems.is_empty() && n < len {
                        return err(at(e.span), Category::ArgCount, format!("Expected {len} values for this array literal, got {n}"));
                    }
                }
                if dynamic {
                    self.dynamic_literal_needs(e)?;
                    self.runtime_proc("__dynamic_array_reserve", e.span)?;
                    self.runtime_proc("__dynamic_array_append", e.span)?;
                }
                Ok(Operand::value(t, None))
            }
            Some(TypeKind::Slice(elem)) => {
                if named.first().copied().unwrap_or(false) {
                    return err(at(e.span), Category::Unsupported, "slice literals with indexed elements are not supported by Vili");
                }
                self.positional_elems(elems, elem, None, "slice literal")?;
                Ok(Operand::value(t, None))
            }
            Some(TypeKind::BitSet { elem, lo, hi, .. }) => {
                if named.first().copied().unwrap_or(false) {
                    return err(at(e.span), Category::Syntax, "'field = value' is not allowed in a bit_set literal");
                }
                let mut mask: Option<BigInt> = Some(BigInt::zero());
                for &el in elems {
                    let ve = self.ex(el);
                    let vo = self.expr(ve, Some(elem))?;
                    self.expect_value_for(ve, &vo, elem)?;
                    self.convert(ve, &vo, elem, "bit_set literal")?;
                    match self.out.const_of(ve.id) {
                        Some(ConstVal::Int(v)) => {
                            let v = v.to_i128().unwrap_or(i128::MAX);
                            if v < lo as i128 || v > hi as i128 {
                                return err(at(ve.span), Category::InvalidOp, format!("Bit field value out of bounds, {v} not in the range {lo}..={hi}"));
                            }
                            mask = mask.map(|m| m.bitwise(&BigInt::from_i128(1).shl((v - lo as i128) as u64), |a, b| a | b));
                        }
                        _ => mask = None,
                    }
                }
                Ok(Operand::value(t, mask.map(ConstVal::Int)))
            }
            // Upstream: an empty literal of any other type is its zero value (`T{}` in
            // generic code with `T = int`).
            _ if elems.is_empty() => Ok(Operand::value(t, None)),
            // M7: `map[K]V{k = v, ...}` (`#+feature dynamic-literals`; upstream
            // `check_compound_literal`, `Type_Map`).
            Some(TypeKind::Map { key, value }) => {
                self.dynamic_literal_allowed(e)?;
                for &el in elems {
                    let ExprKind::FieldValue { field, value: ve } = self.ex(el).kind else {
                        return err(at(self.ex(el).span), Category::Syntax, "Only 'field = value' elements are allowed in a map literal");
                    };
                    let (ke, ve) = (self.ex(field), self.ex(ve));
                    let ko = self.expr(ke, Some(key))?;
                    self.expect_value_for(ke, &ko, key)?;
                    self.convert(ke, &ko, key, "map literal")?;
                    let vo = self.expr(ve, Some(value))?;
                    self.expect_value_for(ve, &vo, value)?;
                    self.convert(ve, &vo, value, "map literal")?;
                }
                self.dynamic_literal_needs(e)?;
                self.need_map(t, e.span, true)?;
                self.runtime_proc("__dynamic_map_reserve", e.span)?;
                Ok(Operand::value(t, None))
            }
            _ => err(at(e.span), Category::TypeMismatch, format!("Invalid type '{}' for a compound literal", self.tname(t))),
        }
    }
}

impl<'a> Checker<'a> {
    /// A non-empty literal of a dynamic array or map (M7, upstream
    /// `check_for_dynamic_literals`): allowed with `#+feature dynamic-literals` in its file
    /// or `-dynamic-literals`. It allocates with `context.allocator`, so the procedure needs
    /// a context. (Upstream rejects one in a non-"odin" procedure that has not assigned
    /// `context`; Vili creates a context there instead, as it does for every runtime call.)
    fn dynamic_literal_allowed(&mut self, e: &Expr) -> PResult<()> {
        let enabled = self.prog.dynamic_literals
            || self
                .file
                .file_tags
                .get(self.cur_file)
                .is_some_and(|tags| tags.iter().any(|tg| tg.name == "feature" && tg.value.split([',', ' ']).any(|f| f.trim() == "dynamic-literals")));
        if !enabled {
            return err(at(e.span), Category::InvalidOp, "Compound literals of dynamic types are disabled by default");
        }
        Ok(())
    }

    /// What a dynamic literal's lowering calls, recorded once its elements are checked:
    /// the runtime, a context and the literal's source location.
    fn dynamic_literal_needs(&mut self, e: &Expr) -> PResult<()> {
        if self.prog.runtime.is_none() {
            return err(at(e.span), Category::Unsupported, "dynamic array and map literals need the runtime ('--runtime')");
        }
        self.need_context();
        let loc = self.location_of(e.span)?;
        self.out.map_locs.insert(self.out.key(e.id.0), Rc::new(loc));
        Ok(())
    }
}
