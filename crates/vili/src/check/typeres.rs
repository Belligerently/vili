//! Type resolution: type expressions to types, named (possibly recursive) type
//! declarations, and the struct / union / enum / bit_set literals (M3B).
//!
//! Rules follow the official compiler (dev-2026-12, `check_type.cpp`, `check_decl.cpp`
//! `check_type_decl`, `is_type_distinct`): a declaration whose value is a
//! `struct`/`union`/`enum`/`bit_field` literal, a procedure type or a `distinct` type
//! creates a new named type; any other type expression (`bit_set` included) declares an
//! alias (M4: `bit_set` and procedure types corrected, found by the `-export-semantics`
//! comparison). A named type exists before its body is resolved, so bodies may refer
//! to it through pointers, slices and multi-pointers; by-value cycles are rejected once
//! every declaration is resolved (`check_layouts`).

use super::*;
use crate::types::{EnumType, Field, LayoutError, StructType, TypeKind, UnionType};

impl<'a> Checker<'a> {
    pub(super) fn resolve_type(&mut self, e: &Expr) -> PResult<TypeId> {
        let t = self.type_expr(e)?;
        self.out.set_ty(e.id, t);
        Ok(t)
    }

    fn type_expr(&mut self, e: &Expr) -> PResult<TypeId> {
        match e.kind {
            ExprKind::Paren(x) => self.resolve_type(self.ex(x)),
            ExprKind::Ident(sym) => {
                let name = self.sym_str(sym);
                let Some(s) = self.lookup(sym) else {
                    return err(at(e.span), Category::Undeclared, format!("Undeclared name: {name}"));
                };
                self.out.set_ident(e.id, s);
                // A named type being declared can be referred to before its body is done.
                if !matches!(self.out.syms[s].kind, SymKind::TypeName(_)) {
                    self.resolve_sym(s)?;
                }
                match &self.out.syms[s].kind {
                    SymKind::TypeName(t) => Ok(*t),
                    SymKind::Unsupported => err(at(e.span), Category::Unsupported, format!("type '{name}' is not supported by Vili")),
                    _ => err(at(e.span), Category::TypeMismatch, format!("'{name}' is not a type")),
                }
            }
            ExprKind::PointerType(x) => {
                let t = self.resolve_type(self.ex(x))?;
                Ok(self.out.tt.pointer(t))
            }
            ExprKind::MultiPointerType(x) => {
                let t = self.resolve_type(self.ex(x))?;
                Ok(self.out.tt.multi_pointer(t))
            }
            ExprKind::SliceType(x) => {
                let t = self.resolve_type(self.ex(x))?;
                Ok(self.out.tt.slice(t))
            }
            ExprKind::ArrayType { len: None, .. } => err(at(e.span), Category::InvalidOp, "'[?]' array types are only allowed with a compound literal"),
            ExprKind::ArrayType { len: Some(len), elem } => {
                let n = self.const_count(self.ex(len), "array length")?;
                let t = self.resolve_type(self.ex(elem))?;
                Ok(self.out.tt.array(n, t))
            }
            ExprKind::TypeidType(None) => Ok(TypeId::TYPEID),
            ExprKind::DynArrayType(x) => {
                let t = self.resolve_type(self.ex(x))?;
                Ok(self.out.tt.intern(TypeKind::DynArray(t)))
            }
            ExprKind::MapType { key, value } => {
                let k = self.resolve_type(self.ex(key))?;
                let v = self.resolve_type(self.ex(value))?;
                Ok(self.out.tt.intern(TypeKind::Map { key: k, value: v }))
            }
            ExprKind::TypeDirective { name, arg: Some(n), ty } if self.nm(&name) == "simd" => {
                let n = self.const_count(self.ex(n), "#simd length")?;
                let t = self.resolve_type(self.ex(ty))?;
                Ok(self.out.tt.intern(TypeKind::Simd { len: n, elem: t }))
            }
            // `#simd[N]T` (the directive applied to an array type).
            ExprKind::TypeDirective { name, arg: None, ty } if self.nm(&name) == "simd" => match self.ex(ty).kind {
                ExprKind::ArrayType { len: Some(len), elem } => {
                    let n = self.const_count(self.ex(len), "#simd length")?;
                    let t = self.resolve_type(self.ex(elem))?;
                    Ok(self.out.tt.intern(TypeKind::Simd { len: n, elem: t }))
                }
                _ => err(at(e.span), Category::TypeMismatch, "#simd requires an array type"),
            },
            ExprKind::TypeDirective { name, .. } if self.nm(&name) != "type" => {
                err(at(e.span), Category::Unsupported, format!("'#{}' types are not supported by Vili yet", self.nm(&name)))
            }
            ExprKind::TypeLit(i) => self.type_lit(i, None),
            // `$T` in an instance's signature: its binding.
            ExprKind::PolyType { name, .. } => match self.lookup(name.sym).map(|s| &self.out.syms[s].kind) {
                Some(SymKind::TypeName(t)) => Ok(*t),
                _ => err(at(e.span), Category::Unsupported, format!("'{}' is not supported by Vili (M1 subset)", self.text(e))),
            },
            ExprKind::Proc(i) => self.proc_type(&self.file.procs[i as usize]),
            ExprKind::TypeDirective { name, arg: None, ty } if self.nm(&name) == "type" => self.resolve_type(self.ex(ty)),
            ExprKind::DistinctType(_) => err(at(e.span), Category::InvalidOp, "'distinct' is only allowed in a type declaration"),
            ExprKind::Selector { x, name } => match self.package_selector(self.ex(x), &name)? {
                Some(s) => {
                    self.out.set_ident(e.id, s);
                    match self.out.syms[s].kind {
                        SymKind::TypeName(t) => Ok(t),
                        _ => err(at(e.span), Category::TypeMismatch, format!("'{}' is not a type", self.text(e))),
                    }
                }
                None => err(at(e.span), Category::TypeMismatch, format!("'{}' is not a type", self.text(e))),
            },
            _ => {
                // Not a type expression: check it as a value for the diagnostic.
                let op = self.expr(e, None)?;
                match op.kind {
                    OpKind::TypeExpr(t) => Ok(t),
                    _ => err(at(e.span), Category::TypeMismatch, format!("'{}' is not a type", self.text(e))),
                }
            }
        }
    }

    /// A non-negative constant integer (array lengths, `#align`).
    pub(super) fn const_count(&mut self, e: &Expr, what: &str) -> PResult<u64> {
        let op = self.expr(e, None)?;
        match &op.val {
            Some(ConstVal::Int(i)) if op.ty.is_integer() => match i.to_i128() {
                // Upstream `check_array_count`: a count must fit in one big-integer digit
                // (60 bits).
                Some(v) if what == "array length" && v >= 1 << 60 => err(at(e.span), Category::InvalidOp, format!("Array count too large, {v}")),
                Some(v) if v >= 0 && v <= i64::MAX as i128 => {
                    if op.ty.is_untyped() {
                        self.set_final(e, TypeId::int(IntTy::Int), op.val.clone());
                    }
                    Ok(v as u64)
                }
                Some(v) if what == "array length" && v < 0 => err(at(e.span), Category::InvalidOp, format!("Invalid negative array count, {v}")),
                _ if what == "array length" && !i.to_decimal().starts_with('-') => {
                    err(at(e.span), Category::InvalidOp, format!("Array count too large, {}", i.to_decimal()))
                }
                _ => err(at(e.span), Category::InvalidOp, format!("Invalid {what} '{}'", i.to_decimal())),
            },
            // `[Enum]T`: enumerated arrays are valid Odin outside Vili's subset.
            _ if matches!(op.kind, OpKind::TypeExpr(_)) => err(at(e.span), Category::Unsupported, "enumerated arrays are not supported by Vili yet"),
            _ => err(at(e.span), Category::TypeMismatch, format!("The {what} must be a constant integer, got '{}'", self.text(e))),
        }
    }

    /// A type declaration `Name :: <type literal>` or `Name :: distinct T`: creates the named
    /// type (bound to `s` before its body is resolved). Returns false for any other value
    /// (aliases and constants are handled by `const_decl`).
    pub(super) fn named_type_decl(&mut self, s: SymId, name: &Name, value: &Expr) -> PResult<bool> {
        let value = strip_parens(self.file, value);
        let (distinct, inner) = match value.kind {
            ExprKind::DistinctType(x) => (true, strip_parens(self.file, self.ex(x))),
            _ => (false, value),
        };
        let lit = match inner.kind {
            // A `bit_set` literal is an alias unless `distinct`.
            ExprKind::TypeLit(i) if distinct || !matches!(self.file.type_lits[i as usize], TypeLit::BitSet { .. }) => Some(i),
            _ => None,
        };
        let proc_type = matches!(inner.kind, ExprKind::Proc(i) if self.file.procs[i as usize].is_type);
        let tname = self.nm(name).to_string();
        let canon = self.canonical_entity_name(&tname);
        let named = match lit {
            Some(i) => {
                let core = match &self.file.type_lits[i as usize] {
                    TypeLit::Struct { .. } => Core::Struct,
                    TypeLit::Union { .. } => Core::Union,
                    TypeLit::Enum { .. } => Core::Enum,
                    TypeLit::BitSet { .. } => Core::BitSet,
                    TypeLit::BitField { .. } => return err(at(inner.span), Category::Unsupported, "'bit_field' types are not supported by Vili (M1 subset)"),
                };
                let named = self.out.tt.declare_named(&tname, core, distinct);
                self.out.syms[s].kind = SymKind::TypeName(named);
                let base = self.type_lit(i, Some(named))?;
                self.out.set_ty(inner.id, named);
                self.out.tt.set_base(named, base);
                named
            }
            None if distinct || proc_type => {
                let base = self.resolve_type(inner)?;
                if base.is_untyped() || base == TypeId::INVALID {
                    return err(at(inner.span), Category::TypeMismatch, format!("Invalid distinct base type '{}'", self.tname(base)));
                }
                let named = self.out.tt.declare_named(&tname, base.core(), true);
                self.out.tt.set_base(named, base);
                self.out.syms[s].kind = SymKind::TypeName(named);
                named
            }
            None => return Ok(false),
        };
        self.out.set_ty(value.id, named);
        self.out.tt.canon.insert(named, canon.into());
        let pkg = self.nm(&self.file.packages.get(self.cur_pkg).map_or(self.file.package, |p| p.name)).into();
        self.out.named_decls.insert(named, super::typeinfo::NamedDecl { pkg, lo: name.span.lo, procedure: self.cur_proc_name().into() });
        self.named_types.push((named, name.span));
        Ok(true)
    }

    /// Upstream `write_canonical_entity_name` for a type declared here: `pkg::Name` at
    /// package scope, `pkg::proc::Name::$N` in a procedure body, N being one more than the
    /// file offset of the innermost enclosing block's brace.
    pub(super) fn canonical_entity_name(&self, name: &str) -> String {
        let pkg = self.nm(&self.file.packages.get(self.cur_pkg).map_or(self.file.package, |p| p.name)).to_string();
        match self.cur_proc {
            Some(pid) => {
                let proc_name = &self.out.procs[pid].name;
                match self.scope_lo.last() {
                    Some(&lo) => {
                        let start = self.file.file_starts.get(self.file.file_of(lo)).copied().unwrap_or(0);
                        format!("{pkg}::{proc_name}::{name}::${}", 1 + lo - start)
                    }
                    None => format!("{pkg}::{proc_name}::{name}"),
                }
            }
            None => format!("{pkg}::{name}"),
        }
    }

    /// Every named type must have a finite layout (no by-value cycles).
    pub(super) fn check_layouts(&mut self) -> PResult<()> {
        // In declaration order (types are recorded as their bodies complete, inner types
        // first), so a cycle is reported at its first declared type, as upstream.
        self.named_types.sort_by_key(|&(_, span)| span.lo);
        for i in 0..self.named_types.len() {
            let (t, span) = self.named_types[i];
            self.layout_of(t, span)?;
        }
        Ok(())
    }

    pub(super) fn layout_of(&mut self, t: TypeId, span: Span) -> PResult<crate::types::Layout> {
        match self.out.tt.layout(t) {
            Ok(l) => Ok(l),
            Err(LayoutError::Cycle(c)) => {
                let names: Vec<String> = c.iter().map(|&x| self.tname(x)).collect();
                err(at(span), Category::InvalidOp, format!("Illegal declaration cycle of `{}`", names.join("` -> `")))
            }
            Err(LayoutError::NoLayout(x)) => err(at(span), Category::InvalidOp, format!("Type '{}' is not complete here", self.tname(x))),
            Err(LayoutError::TooLarge(x)) => err(
                at(span),
                Category::Unsupported,
                format!("Type '{}' is larger than {} bytes, which Vili does not support yet", self.tname(x), crate::types::layout::MAX_SIZE),
            ),
        }
    }

    pub(super) fn size_of(&mut self, t: TypeId, span: Span) -> PResult<u64> {
        Ok(self.layout_of(t, span)?.size)
    }

    fn field_name(&mut self, n: &Name) -> Sym {
        let s = self.nm(n).to_string();
        self.out.tt.names.intern(&s)
    }

    /// `#align(N)`: a power of two up to 64 (upstream limit for records).
    fn record_align(&mut self, a: Option<ExprId>) -> PResult<u64> {
        let Some(a) = a else { return Ok(0) };
        let e = self.ex(a);
        let n = self.const_count(e, "alignment")?;
        if n == 0 || !n.is_power_of_two() {
            return err(at(e.span), Category::InvalidOp, format!("#align must be a power of 2, got {n}"));
        }
        if n > crate::types::layout::MAX_ALIGN {
            return err(at(e.span), Category::Unsupported, format!("#align({n}) above {} is not supported by Vili", crate::types::layout::MAX_ALIGN));
        }
        Ok(n)
    }

    /// The structural type of a type literal. `named` is the type being declared, if any
    /// (enum member constants take it as their type).
    pub(super) fn type_lit(&mut self, i: u32, named: Option<TypeId>) -> PResult<TypeId> {
        let file = self.file;
        match &file.type_lits[i as usize] {
            TypeLit::Struct { fields, packed, raw_union, align, params, where_clauses, directives } => {
                if let Some(p) = params.first() {
                    return err(at(p.name.span), Category::Unsupported, "polymorphic structs are not supported by Vili (M1 subset)");
                }
                if let Some(&w) = where_clauses.first() {
                    return err(at(self.ex(w).span), Category::Unsupported, "'where' clauses are not supported by Vili (M1 subset)");
                }
                if let Some((n, _)) = directives.first() {
                    return err(at(n.span), Category::Unsupported, format!("struct directive #{} is not supported by Vili (M1 subset)", self.nm(n)));
                }

                if *packed && *raw_union {
                    let first = fields.first().map_or(Span::default(), |f| f.names[0].span);
                    return err(at(first), Category::InvalidOp, "'#raw_union' cannot also be '#packed'");
                }
                if let (true, Some(a)) = (*packed, align) {
                    // Upstream `ST_ALIGN`: checked before the alignment value.
                    return err(at(self.ex(*a).span), Category::InvalidOp, "'#align' cannot be applied with '#packed'");
                }
                let align = self.record_align(*align)?;
                let mut out: Vec<Field> = Vec::new();
                let mut seen: Vec<Sym> = Vec::new();
                for StructField { names, ty, using, tag } in fields {
                    let tag: Option<Box<str>> = tag.map(|l| String::from_utf8_lossy(self.file.lit(l)).into());
                    let t = self.resolve_type(self.ex(*ty))?;
                    if t.is_untyped() || t == TypeId::INVALID {
                        return err(at(self.ex(*ty).span), Category::TypeMismatch, "Invalid field type");
                    }
                    if *using && t.core() != Core::Struct {
                        // Upstream also allows `using` on pointers to structs.
                        return err(at(names[0].span), Category::Unsupported, "'using' fields of a type other than a struct are not supported by Vili yet");
                    }
                    for n in names {
                        let fname = self.field_name(n);
                        if self.nm(n) != "_" && seen.contains(&fname) {
                            return err(at(n.span), Category::Redeclared, format!("'{}' is already declared in this struct", self.nm(n)));
                        }
                        seen.push(fname);
                        out.push(Field { name: fname, ty: t, using: *using, tag: tag.clone() });
                    }
                }
                let st = StructType { fields: out.into(), packed: *packed, raw_union: *raw_union, align, ..Default::default() };
                Ok(self.out.tt.intern(TypeKind::Struct(st)))
            }
            TypeLit::BitField { .. } => err(at(Span::default()), Category::Unsupported, "'bit_field' types are not supported by Vili (M1 subset)"),
            TypeLit::Union { variants, no_nil, shared_nil, align, params, where_clauses, directives } => {
                if let Some(p) = params.first() {
                    return err(at(p.name.span), Category::Unsupported, "polymorphic unions are not supported by Vili (M1 subset)");
                }
                if let Some(&w) = where_clauses.first() {
                    return err(at(self.ex(w).span), Category::Unsupported, "'where' clauses are not supported by Vili (M1 subset)");
                }
                if let Some((n, _)) = directives.first() {
                    return err(at(n.span), Category::Unsupported, format!("union directive #{} is not supported by Vili (M1 subset)", self.nm(n)));
                }
                let align = self.record_align(*align)?;
                if *no_nil && *shared_nil {
                    return err(
                        at(file.expr(variants.first().copied().unwrap_or(ExprId(0))).span),
                        Category::InvalidOp,
                        "#shared_nil and #no_nil cannot be used together",
                    );
                }
                let mut vs: Vec<TypeId> = Vec::new();
                for &v in variants {
                    let ve = self.ex(v);
                    let t = self.resolve_type(ve)?;
                    if t.is_untyped() || t == TypeId::INVALID {
                        return err(at(ve.span), Category::TypeMismatch, "Invalid union variant type");
                    }
                    if Some(t) == named {
                        return err(at(ve.span), Category::InvalidOp, "A union cannot contain itself");
                    }
                    if vs.contains(&t) {
                        return err(at(ve.span), Category::Redeclared, format!("Duplicate variant type '{}'", self.tname(t)));
                    }
                    if *shared_nil && !TypeTable::nillable(t.core()) {
                        return err(
                            at(ve.span),
                            Category::TypeMismatch,
                            format!("Each variant of a #shared_nil union must be nillable, got '{}'", self.tname(t)),
                        );
                    }
                    vs.push(t);
                }
                if *no_nil && vs.len() < 2 {
                    let sp = variants.first().map_or(Span::default(), |&v| self.ex(v).span);
                    return err(at(sp), Category::InvalidOp, "A #no_nil union must have at least two variants");
                }
                let u = UnionType { variants: vs.into(), no_nil: *no_nil, shared_nil: *shared_nil, align };
                Ok(self.out.tt.intern(TypeKind::Union(u)))
            }
            TypeLit::Enum { base, fields } => {
                let bt = match base {
                    Some(b) => {
                        let be = self.ex(*b);
                        let t = self.resolve_type(be)?;
                        if !t.is_integer() || t.is_untyped() {
                            return err(at(be.span), Category::TypeMismatch, format!("Base type for enumeration must be an integer, got '{}'", self.tname(t)));
                        }
                        if is_wide(t) {
                            return no_wide(be.span, "an enum backed");
                        }
                        t
                    }
                    None => TypeId::int(IntTy::Int),
                };
                let it = bt.int_ty().expect("integer base");
                let mut out: Vec<(Sym, i128)> = Vec::new();
                let mut next: i128 = 0;
                // Earlier members are visible (as constants of the base type) in later values.
                self.scopes.push(Scope::default());
                let r = (|| -> PResult<()> {
                    for (n, v) in fields {
                        let val = match v {
                            Some(v) => {
                                let ve = self.ex(*v);
                                let op = self.expr(ve, Some(bt))?;
                                self.convert(ve, &op, bt, "enumeration value")?;
                                match self.out.const_of(ve.id) {
                                    Some(ConstVal::Int(i)) => i.to_i128().expect("typed constant"),
                                    _ => return err(at(ve.span), Category::TypeMismatch, "Enumeration value must be a constant integer"),
                                }
                            }
                            None => next,
                        };
                        if !it.contains(&BigInt::from_i128(val)) {
                            return err(at(n.span), Category::ConstOverflow, format!("Enumeration value '{val}' cannot be represented by '{}'", it.name()));
                        }
                        let fname = self.field_name(n);
                        if out.iter().any(|f| f.0 == fname) {
                            return err(at(n.span), Category::Redeclared, format!("'{}' is already declared in this enumeration", self.nm(n)));
                        }
                        out.push((fname, val));
                        self.declare(n, SymKind::Const { ty: bt, val: ConstVal::Int(BigInt::from_i128(val)) })?;
                        next = val.wrapping_add(1);
                    }
                    Ok(())
                })();
                self.scopes.pop();
                r?;
                Ok(self.out.tt.intern(TypeKind::Enum(EnumType { base: bt, fields: out.into() })))
            }
            TypeLit::BitSet { elem, range, underlying } => {
                let (et, lo, hi) = match (elem, range) {
                    (Some(e), _) => {
                        let ee = self.ex(*e);
                        let t = self.resolve_type(ee)?;
                        if t.core() != Core::Enum {
                            return err(
                                at(ee.span),
                                Category::TypeMismatch,
                                format!("Expected an enum type or a range for a bit_set, got '{}'", self.tname(t)),
                            );
                        }
                        let (lo, hi) = self.enum_bounds(t, ee.span)?;
                        (t, lo, hi)
                    }
                    (None, Some((lo, hi, inclusive))) => {
                        let (le, he) = (self.ex(*lo), self.ex(*hi));
                        let lop = self.expr(le, None)?;
                        let hop = self.expr(he, None)?;
                        let (Some(ConstVal::Int(a)), Some(ConstVal::Int(b))) = (&lop.val, &hop.val) else {
                            return err(at(le.span), Category::TypeMismatch, "bit_set ranges must be constant integers");
                        };
                        let (a, b) = (a.to_i128().unwrap_or(i128::MAX), b.to_i128().unwrap_or(i128::MAX));
                        let b = if *inclusive { b } else { b - 1 };
                        let t = match (lop.ty, hop.ty) {
                            (a, _) if !a.is_untyped() => a,
                            (_, b) if !b.is_untyped() => b,
                            (TypeId::UNTYPED_RUNE, _) | (_, TypeId::UNTYPED_RUNE) => TypeId::int(IntTy::Rune),
                            _ => TypeId::int(IntTy::Int),
                        };
                        if !t.is_integer() {
                            return err(at(le.span), Category::TypeMismatch, "bit_set ranges must be integers");
                        }
                        self.set_final(le, t, lop.val.clone());
                        self.set_final(he, t, hop.val.clone());
                        (t, a, b)
                    }
                    (None, None) => unreachable!("parser"),
                };
                let span = match (elem, range) {
                    (Some(e), _) => self.ex(*e).span,
                    (None, Some((lo, _, _))) => self.ex(*lo).span,
                    _ => unreachable!(),
                };
                if lo > hi {
                    return err(at(span), Category::InvalidOp, "Invalid bit_set range");
                }
                // Upstream `check_bit_set_type`: with an underlying type, an enum element's
                // lower bound becomes 0 (a range keeps its bound but must not be negative),
                // and the range must fit the underlying type's bits.
                let mut lo = lo;
                let ut = match underlying {
                    Some(u) => {
                        let ue = self.ex(*u);
                        let t = self.resolve_type(ue)?;
                        if !t.is_integer() || t.is_untyped() {
                            return err(
                                at(ue.span),
                                Category::TypeMismatch,
                                format!("Expected an underlying integer or array of integers for the bit set, got {}", self.tname(t)),
                            );
                        }
                        if is_wide(t) {
                            return no_wide(ue.span, "a bit_set backed");
                        }
                        let bits = t.int_ty().unwrap().bits() as i128;
                        let is_enum = elem.is_some();
                        if lo < 0 {
                            let msg = if is_enum {
                                format!(
                                    "bit_set does not allow a negative lower bound ({lo}) of the element type '{}' when an underlying type is set",
                                    self.tname(et)
                                )
                            } else {
                                format!("bit_set does not allow a negative lower bound ({lo}) when an underlying type is set")
                            };
                            return err(at(span), Category::InvalidOp, msg);
                        }
                        let forced = lo > 0 && is_enum;
                        if forced {
                            lo = 0;
                        }
                        if hi - lo >= bits {
                            let required = hi - if lo > 0 && !is_enum { 0 } else { lo } + 1;
                            let note = if forced || (lo > 0 && !is_enum) {
                                " (internally the lower bound was changed to 0 as an underlying type was set)"
                            } else {
                                ""
                            };
                            return err(
                                at(span),
                                Category::InvalidOp,
                                format!("bit_set range is greater than {bits} bits, {required} bits are required{note}"),
                            );
                        }
                        Some(t)
                    }
                    None => None,
                };
                // Upstream (no underlying type): `upper - lower >= 128` is an error, computed in
                // i64; when that subtraction wraps, upstream accepts the range, which Vili
                // refuses below as unsupported.
                let in_i64 = lo >= i64::MIN as i128 && hi <= i64::MAX as i128;
                if underlying.is_none() && in_i64 && (hi - lo) >= 128 && (hi - lo) <= i64::MAX as i128 {
                    return err(at(span), Category::InvalidOp, format!("bit_set range is greater than 128 bits, {} bits are required", hi - lo + 1));
                }
                if hi - lo >= 64 || !in_i64 {
                    return err(at(span), Category::Unsupported, "bit_sets of more than 64 bits are not supported by Vili");
                }
                Ok(self.out.tt.intern(TypeKind::BitSet { elem: et, lo: lo as i64, hi: hi as i64, underlying: ut }))
            }
        }
    }

    /// Smallest and largest member value of an enum (0, 0 when it has none).
    pub(super) fn enum_bounds(&mut self, t: TypeId, span: Span) -> PResult<(i128, i128)> {
        let Some(TypeKind::Enum(e)) = self.out.tt.base(t).map(|b| self.out.tt.kind(b).clone()) else {
            return err(at(span), Category::InvalidOp, format!("Type '{}' is not complete here", self.tname(t)));
        };
        let lo = e.fields.iter().map(|f| f.1).min().unwrap_or(0);
        let hi = e.fields.iter().map(|f| f.1).max().unwrap_or(0);
        Ok((lo, hi))
    }
}
