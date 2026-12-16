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
                let o = self.expr(xe, None)?;
                self.expect_value(xe, &o)?;
                let compound = matches!(inner.kind, ExprKind::Compound { .. });
                // `&m[k]` (M5, upstream `Addressing_MapIndex`): a pointer to the value, or
                // nil when the key is absent; nothing is inserted.
                if self.is_map_index(inner) {
                    let t = self.out.tt.pointer(o.ty);
                    return Ok(Operand::value(t, None));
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
                    _ => err(at(xe.span), Category::InvalidOp, format!("Cannot dereference '{}' of type '{}'", self.text(xe), self.tname(o.ty))),
                }
            }
            ExprKind::Index { x, i } => self.index(e, self.ex(x), self.ex(i)),
            ExprKind::Slice { x, lo, hi } => self.slice_expr(e, self.ex(x), lo.map(|l| self.ex(l)), hi.map(|h| self.ex(h))),
            ExprKind::Selector { x, name } => {
                if let Some(s) = self.package_selector(self.ex(x), &name)? {
                    return self.sym_operand(e, s, self.nm(&name));
                }
                self.selector(e, self.ex(x), name)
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
                None => err(at(e.span), Category::Unsupported, format!("'{}' is not supported by Vili (M1 subset)", self.text(e))),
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
            ExprKind::DynArrayType(_) | ExprKind::MapType { .. } | ExprKind::TypeDirective { .. } => {
                let t = self.resolve_type(e)?;
                Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false })
            }
            ExprKind::OrReturn(x) => self.or_return(e, x, hint),
            ExprKind::OrElse { x, y } => self.or_else(e, x, y, hint),
            ExprKind::OrBranch { x, is_continue, label } => self.or_branch(e, x, is_continue, label),
            _ => err(at(e.span), Category::Unsupported, format!("'{}' is not supported by Vili (M1 subset)", self.text(e))),
        }
    }

    /// An index operand: any integer type; untyped constants become `int`.
    fn index_operand_signed(&mut self, i: &Expr) -> PResult<()> {
        let o = self.expr(i, Some(TypeId::int(IntTy::Int)))?;
        self.expect_value(i, &o)?;
        let t = if o.ty.is_untyped() { TypeId::int(IntTy::Int) } else { o.ty };
        // An integer or an enum value (upstream `check_index_value`, M5).
        if !(t.is_integer() || t.core() == Core::Enum) {
            return err(at(i.span), Category::TypeMismatch, format!("Index '{}' must be an integer", self.text(i)));
        }
        self.convert(i, &o, t, "index")
    }

    /// A constant index of an array literal element, relative to the first element (for an
    /// enumerated array, `index` is its enum type and smallest value).
    fn literal_index(&mut self, i: &Expr, index: Option<(TypeId, i128)>) -> PResult<i128> {
        let Some((et, min)) = index else {
            return match self.index_operand(i)? {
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

    fn index_operand(&mut self, i: &Expr) -> PResult<Option<i128>> {
        let o = self.expr(i, Some(TypeId::int(IntTy::Int)))?;
        self.expect_value(i, &o)?;
        let t = if o.ty.is_untyped() { TypeId::int(IntTy::Int) } else { o.ty };
        // An integer or an enum value (upstream `check_index_value`, M5).
        if !(t.is_integer() || t.core() == Core::Enum) {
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
        // Upstream reports a failed bounds check at the index operand (`ast_token`).
        self.record_check_loc(i.id.0, i.span.lo);
        let o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        // Upstream indexes through a pointer (`type_deref`).
        let (t, via_ptr) = match self.base_kind(o.ty) {
            Some(TypeKind::Pointer(inner)) if matches!(inner.core(), Core::Array | Core::Map | Core::Slice | Core::DynArray | Core::EnumArray) => (inner, true),
            _ => (o.ty, false),
        };
        // `string16` (M5): its `u16` code units, not addressable.
        if t.core() == Core::String16 {
            self.index_operand(i)?;
            return Ok(Operand::value(TypeId::int(IntTy::U16), None));
        }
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
            Some(TypeKind::Pointer(inner)) if matches!(inner.core(), Core::Array | Core::Slice | Core::DynArray | Core::String | Core::String16) => {
                (inner, true)
            }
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

    /// The variants of union `u` (recursively) that are enums with a member `name`.
    fn implicit_union_candidates(&self, u: TypeId, name: &Name, found: &mut Vec<TypeId>, depth: u32) {
        if depth > 16 {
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
            Some(TypeKind::Pointer(inner)) if matches!(inner.core(), Core::Struct | Core::DynArray | Core::Map | Core::Any) => (inner, true),
            _ => (o.ty, false),
        };
        let fname = self.nm(&name).to_string();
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
            Some((index, fty)) => {
                self.out.selections.insert(self.out.key(e.id.0), Selection::Field { index, deref });
                Ok(Operand { ty: fty, val: None, kind: OpKind::Value, addr: o.addr || deref })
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
                // Upstream reports at the start of the selector expression.
                err(at(e.span), Category::Undeclared, format!("'{}' of type '{}' has no field '{fname}'", self.text(x), self.tname(o.ty)))
            }
        }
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
                        self.out.field_elems.insert(self.out.key(el.0), k as u32);
                        let ve = self.ex(el);
                        let vo = self.expr(ve, Some(fty))?;
                        self.expect_value_for(ve, &vo, fty)?;
                        self.convert(ve, &vo, fty, "structure literal")?;
                    }
                }
                Ok(Operand::value(t, None))
            }
            Some(k @ (TypeKind::Array { .. } | TypeKind::Simd { .. } | TypeKind::EnumArray { .. })) => {
                // M5: enumerated arrays (`[Enum]T{.A = x}`) index by enum value minus the
                // smallest one; `lo..=hi = v` / `lo..<hi = v` set a range of elements.
                let (len, elem, index) = match k {
                    TypeKind::Array { len, elem } | TypeKind::Simd { len, elem } => (len, elem, None),
                    TypeKind::EnumArray { len, elem, index, min, .. } => (len, elem, Some((index, min))),
                    _ => unreachable!(),
                };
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
                            return err(at(fe.span), Category::InvalidOp, format!("Index {shown} is out of bounds (0..<{len}) for array literal"));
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
                        self.expect_value_for(ve, &vo, elem)?;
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
                    self.expect_value_for(ve, &vo, elem)?;
                    self.convert(ve, &vo, elem, "slice literal")?;
                }
                Ok(Operand::value(t, None))
            }
            Some(TypeKind::BitSet { .. }) if !elems.is_empty() && self.out.tt.is_wide_bit_set(t) => err(
                at(e.span),
                Category::Unsupported,
                "operations on bit_sets of more than 64 bits are not supported by Vili yet (only copies, transmutes and 'for in')",
            ),
            Some(TypeKind::BitSet { elem, lo, hi, .. }) => {
                if named.first().copied().unwrap_or(false) {
                    return err(at(e.span), Category::Syntax, "'field = value' is not allowed in a bit_set literal");
                }
                let mut mask: Option<u64> = Some(0);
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
                            mask = mask.map(|m| m | 1u64 << (v - lo as i128));
                        }
                        _ => mask = None,
                    }
                }
                Ok(Operand::value(t, mask.map(|m| ConstVal::Int(BigInt::from_i128(m as i128)))))
            }
            // Upstream: an empty literal of any other type is its zero value (`T{}` in
            // generic code with `T = int`).
            _ if elems.is_empty() => Ok(Operand::value(t, None)),
            _ => err(at(e.span), Category::TypeMismatch, format!("Invalid type '{}' for a compound literal", self.tname(t))),
        }
    }
}
