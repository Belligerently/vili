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
                if matches!(self.out.syms[s].kind, SymKind::InProgress)
                    && let Some(t) = self.reresolve_alias(s)?
                {
                    return Ok(t);
                }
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
            ExprKind::ArrayType { len: Some(len), elem } => self.array_type(self.ex(len), self.ex(elem), false),
            // `#sparse [Enum]T` (M5).
            ExprKind::TypeDirective { name, arg: None, ty } if self.nm(&name) == "sparse" => match self.ex(ty).kind {
                ExprKind::ArrayType { len: Some(len), elem } => self.array_type(self.ex(len), self.ex(elem), true),
                _ => err(at(e.span), Category::TypeMismatch, "#sparse requires an enumerated array type"),
            },
            ExprKind::TypeidType(None) => Ok(TypeId::TYPEID),
            ExprKind::DynArrayType(x) => {
                let t = self.resolve_type(self.ex(x))?;
                Ok(self.out.tt.intern(TypeKind::DynArray(t)))
            }
            // `[dynamic; N]T` (M7): the capacity is checked as an array count (upstream
            // `check_array_count`).
            ExprKind::FixedDynArrayType { cap, elem } => {
                let n = self.const_count(self.ex(cap), "array length")?;
                let t = self.resolve_type(self.ex(elem))?;
                Ok(self.out.tt.fixed_dyn_array(n, t))
            }
            ExprKind::MapType { key, value } => {
                let k = self.resolve_type(self.ex(key))?;
                let v = self.resolve_type(self.ex(value))?;
                Ok(self.out.tt.intern(TypeKind::Map { key: k, value: v }))
            }
            ExprKind::TypeDirective { name, arg: Some(n), ty } if self.nm(&name) == "simd" => {
                let (ne, te) = (self.ex(n), self.ex(ty));
                let n = self.const_count(ne, "#simd length")?;
                let t = self.resolve_type(te)?;
                self.simd_type(n, ne, t, te)
            }
            // `#simd[N]T` (the directive applied to an array type).
            ExprKind::TypeDirective { name, arg: None, ty } if self.nm(&name) == "simd" => match self.ex(ty).kind {
                ExprKind::ArrayType { len: Some(len), elem } => {
                    let (ne, te) = (self.ex(len), self.ex(elem));
                    let n = self.const_count(ne, "#simd length")?;
                    let t = self.resolve_type(te)?;
                    self.simd_type(n, ne, t, te)
                }
                _ => err(at(e.span), Category::TypeMismatch, "#simd requires an array type"),
            },
            ExprKind::TypeDirective { name, arg: None, ty } if self.nm(&name) == "soa" => self.resolve_soa(e, self.ex(ty)),
            ExprKind::TypeDirective { name, .. } if self.nm(&name) != "type" => {
                err(at(e.span), Category::Unsupported, format!("'#{}' types are not supported by Vili yet", self.nm(&name)))
            }
            ExprKind::TypeLit(i) => self.type_lit(i, None, e.span),
            // `$T` in an instance's signature: its binding.
            ExprKind::PolyType { name, .. } => match self.lookup(name.sym).map(|s| &self.out.syms[s].kind) {
                Some(SymKind::TypeName(t)) => Ok(*t),
                _ => err(at(e.span), Category::Unsupported, format!("'{}' is not supported by Vili yet", self.text(e))),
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
                None => {
                    // A type parameter of a polymorphic record instance (`Chan(f32).T`, M5.5).
                    let o = self.expr(e, None)?;
                    match o.kind {
                        OpKind::TypeExpr(t) => Ok(t),
                        _ => err(at(e.span), Category::TypeMismatch, format!("'{}' is not a type", self.text(e))),
                    }
                }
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

    /// `[N]T`, or the enumerated array `[Enum]T` (M5, upstream `check_array_type_internal`).
    fn array_type(&mut self, len: &Expr, elem: &Expr, sparse: bool) -> PResult<TypeId> {
        let op = self.expr(len, None)?;
        let OpKind::TypeExpr(index) = op.kind else {
            if sparse {
                return err(at(len.span), Category::InvalidOp, "Invalid tag applied to an array, got #sparse");
            }
            let n = self.const_count(len, "array length")?;
            let t = self.resolve_type(elem)?;
            return Ok(self.out.tt.array(n, t));
        };
        self.out.set_ty(len.id, index);
        let Some(TypeKind::Enum(en)) = self.base_kind(index) else {
            return err(at(len.span), Category::TypeMismatch, format!("Invalid index type for an enumerated array, got '{}'", self.tname(index)));
        };
        let t = self.resolve_type(elem)?;
        let (min, len_n) = match (en.fields.iter().map(|f| f.1).min(), en.fields.iter().map(|f| f.1).max()) {
            (Some(lo), Some(hi)) => {
                let n = hi - lo + 1;
                if n > i64::MAX as i128 {
                    return err(at(len.span), Category::InvalidOp, format!("Enumerated array length too large, {n}"));
                }
                (lo, n as u64)
            }
            _ => (0, 0),
        };
        if !sparse && len_n > en.fields.len() as u64 {
            return err(
                at(len.span),
                Category::InvalidOp,
                format!(
                    "Non-contiguous enumeration used as an index in an enumerated array\n\tenumerated array length: {len_n}\n\tenum field count: {}\n\tSuggestion: prepend #sparse to the enumerated array to allow for non-contiguous elements",
                    en.fields.len()
                ),
            );
        }
        Ok(self.out.tt.intern(TypeKind::EnumArray { elem: t, index, min, len: len_n, sparse }))
    }

    /// A non-negative constant integer (array lengths, `#align`).
    /// `#simd[n]t` (M7.5: upstream's element and length rules were not checked): the
    /// element's base type is an integer of at most 64 bits, a float or a boolean of
    /// native byte order, or `rawptr` (upstream `is_type_valid_vector_elem`); the length is
    /// a power of two of at most 64 (`SIMD_ELEMENT_COUNT_MAX`).
    fn simd_type(&mut self, n: u64, ne: &Expr, t: TypeId, te: &Expr) -> PResult<TypeId> {
        let b = self.out.tt.base(t).unwrap_or(t);
        let valid = matches!(self.out.tt.kind(b), TypeKind::Predeclared)
            && match b.core() {
                Core::Int(i) => !i.is_wide(),
                Core::F16 | Core::F32 | Core::F64 | Core::Rawptr => true,
                _ => b.is_boolean(),
            };
        if !valid {
            return err(
                at(te.span),
                Category::TypeMismatch,
                format!(
                    "Invalid element type for #simd, expected an integer, float, boolean, or 'rawptr' with no specific endianness, got '{}'",
                    self.tname(t)
                ),
            );
        }
        if n < 1 || !n.is_power_of_two() {
            return err(at(ne.span), Category::InvalidOp, format!("Invalid length for #simd, expected a power of two length, got '{n}'"));
        }
        if n > 64 {
            return err(at(ne.span), Category::InvalidOp, format!("#simd support a maximum element count of 64, got {n}"));
        }
        Ok(self.out.tt.intern(TypeKind::Simd { len: n, elem: t }))
    }

    pub(super) fn const_count(&mut self, e: &Expr, what: &str) -> PResult<u64> {
        let op = self.expr(e, None)?;
        match &op.val {
            // An integer or enum constant (upstream `check_array_count` takes the core
            // type: `[Token_Kind.COUNT]string`, M5.5).
            Some(ConstVal::Int(i)) if op.ty.is_integer() || op.ty.core() == Core::Enum => match i.to_i128() {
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
        let early_core = |e: &Expr| match e.kind {
            ExprKind::PointerType(_) => Some(Core::Pointer),
            ExprKind::MultiPointerType(_) => Some(Core::MultiPointer),
            ExprKind::SliceType(_) => Some(Core::Slice),
            ExprKind::DynArrayType(_) => Some(Core::DynArray),
            ExprKind::MapType { .. } => Some(Core::Map),
            ExprKind::Proc(_) if proc_type => Some(Core::Proc),
            _ => None,
        };
        let tname = self.nm(name).to_string();
        let canon = self.canonical_entity_name(&tname);
        // A polymorphic record (M5): a template, instantiated by `Name(args)`.
        if let Some(i) = lit
            && !distinct
            && matches!(&self.file.type_lits[i as usize], TypeLit::Struct { params, .. } | TypeLit::Union { params, .. } if !params.is_empty())
        {
            let t = self.record_templates.len();
            // Upstream checks a polymorphic `#no_nil` union with exactly one variant at its
            // declaration; other counts are checked per instance (M5.5 hardening, #2395).
            if let TypeLit::Union { no_nil: true, variants, .. } = &self.file.type_lits[i as usize]
                && variants.len() == 1
            {
                return err(at(inner.span), Category::InvalidOp, "A union with #no_nil must have at least 2 variants");
            }
            self.record_templates.push(super::poly_record::RecordTemplate {
                name: tname,
                canon,
                lit: i,
                file: self.cur_file,
                lo: name.span.lo,
                span: inner.span,
            });
            self.out.syms[s].kind = SymKind::RecordTemplate(t);
            return Ok(true);
        }
        let named = match lit {
            Some(i) => {
                let core = match &self.file.type_lits[i as usize] {
                    TypeLit::Struct { .. } => Core::Struct,
                    TypeLit::Union { .. } => Core::Union,
                    TypeLit::Enum { .. } => Core::Enum,
                    TypeLit::BitSet { .. } => Core::BitSet,
                    TypeLit::BitField { .. } => Core::BitField,
                };
                let named = self.out.tt.declare_named(&tname, core, distinct);
                self.out.syms[s].kind = SymKind::TypeName(named);
                let base = self.type_lit(i, Some(named), inner.span)?;
                self.out.set_ty(inner.id, named);
                self.out.tt.set_base(named, base);
                named
            }
            // When the base's class is evident from the syntax, the name is bound before the
            // base is resolved, as upstream does for every named type (M5.5: `Thread_Proc ::
            // #type proc(^Thread)` with a `Thread_Proc` field in `Thread`, and json's `Array
            // :: distinct [dynamic]Value` inside `Value`, were refused as cyclic).
            None if (distinct || proc_type) && early_core(inner).is_some() => {
                let core = early_core(inner).expect("checked");
                let named = self.out.tt.declare_named(&tname, core, true);
                self.out.syms[s].kind = SymKind::TypeName(named);
                let base = self.resolve_type(inner)?;
                if base.is_untyped() || base == TypeId::INVALID || base.core() != core {
                    return err(at(inner.span), Category::TypeMismatch, format!("Invalid distinct base type '{}'", self.tname(base)));
                }
                if distinct && self.out.tt.base(base).is_some_and(|b| b != base) {
                    self.out.distinct_of.insert(named, base);
                }
                self.out.tt.set_base(named, base);
                named
            }
            None if distinct || proc_type => {
                let base = self.resolve_type(inner)?;
                if base.is_untyped() || base == TypeId::INVALID {
                    return err(at(inner.span), Category::TypeMismatch, format!("Invalid distinct base type '{}'", self.tname(base)));
                }
                let named = self.out.tt.declare_named(&tname, base.core(), true);
                if distinct && self.out.tt.base(base).is_some_and(|b| b != base) {
                    self.out.distinct_of.insert(named, base);
                }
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

    /// `#align(N)`: a power of two; Vili supports up to `MAX_RECORD_ALIGN` (upstream has no
    /// limit).
    fn record_align(&mut self, a: Option<ExprId>) -> PResult<u64> {
        self.record_align_named(a, "align")
    }

    /// A record alignment directive `#name(N)` (`align`, `min_field_align`,
    /// `max_field_align`; upstream `check_custom_align`): 0 when absent.
    fn record_align_named(&mut self, a: Option<ExprId>, name: &str) -> PResult<u64> {
        let Some(a) = a else { return Ok(0) };
        let e = self.ex(a);
        let n = self.const_count(e, "alignment")?;
        if n == 0 || !n.is_power_of_two() {
            return err(at(e.span), Category::InvalidOp, format!("#{name} must be a power of 2, got {n}"));
        }
        if n > crate::types::layout::MAX_RECORD_ALIGN {
            return err(at(e.span), Category::Unsupported, format!("#{name}({n}) above {} is not supported by Vili", crate::types::layout::MAX_RECORD_ALIGN));
        }
        Ok(n)
    }

    /// `bit_field Backing { name: T | bits, .. }` (M7), validated as upstream
    /// `check_bit_field_type`.
    fn bit_field_type(&mut self, backing: ExprId, fields: &'a [crate::ast::BitFieldField], lit_span: Span) -> PResult<TypeId> {
        use crate::types::{BitFieldMember, BitFieldType};
        let be = self.ex(backing);
        let bt = self.resolve_type(be)?;
        let valid_backing = match self.base_kind(bt) {
            _ if bt.is_untyped() => false,
            Some(TypeKind::Array { elem, .. }) => is_integer_like(elem),
            _ => is_integer_like(bt),
        };
        if !valid_backing {
            return err(at(be.span), Category::TypeMismatch, "Backing type for a bit_field must be an integer or an array of an integer");
        }
        let max_bits = 8 * self.size_of(bt, be.span)?;
        let mut out: Vec<BitFieldMember> = Vec::with_capacity(fields.len());
        let mut seen: Vec<Sym> = Vec::new();
        let mut offset: u64 = 0;
        for f in fields {
            let te = self.ex(f.ty);
            let t = self.resolve_type(te)?;
            let size = self.size_of(t, te.span)?;
            if size > 8 {
                return err(at(te.span), Category::TypeMismatch, format!("The type of a bit_field's field must be <= 8 bytes, got {size}"));
            }
            if t.is_untyped() {
                return err(
                    at(te.span),
                    Category::TypeMismatch,
                    format!("The type of a bit_field's field must be a typed integer, enum, or boolean, got {}", self.tname(t)),
                );
            }
            if !(is_integer_like(t) || t.core() == Core::Enum || t.is_boolean()) {
                return err(
                    at(te.span),
                    Category::TypeMismatch,
                    format!("The type of a bit_field's field must be an integer, enum, or boolean, got {}", self.tname(t)),
                );
            }
            let we = self.ex(f.width);
            let wo = self.expr(we, None)?;
            let Some(wv) = wo.val.clone() else {
                return err(at(we.span), Category::InvalidOp, "A bit_field's specified bit size must be a constant");
            };
            let bits = match wv {
                ConstVal::Int(i) => i.to_i128().map(|v| v.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
                ConstVal::Float(x) => x.as_integer().and_then(|i| i.to_i128()).map(|v| v.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
                _ => None,
            };
            let Some(bits) = bits else {
                return err(
                    at(we.span),
                    Category::TypeMismatch,
                    format!("Expected an integer constant value for the specified bit size, got {}", self.text(we)),
                );
            };
            let fname = self.field_name(&f.name);
            if seen.contains(&fname) {
                return err(at(f.name.span), Category::Redeclared, format!("'{}' is already declared in this bit_field", self.nm(&f.name)));
            }
            seen.push(fname);
            if bits <= 0 {
                return err(at(we.span), Category::InvalidOp, format!("A bit_field's specified bit size cannot be <= 0, got {bits}"));
            }
            if bits > 64 {
                return err(at(we.span), Category::InvalidOp, format!("A bit_field's specified bit size cannot exceed 64 bits, got {bits}"));
            }
            if bits as u64 > 8 * size {
                return err(
                    at(we.span),
                    Category::InvalidOp,
                    format!("A bit_field's specified bit size cannot exceed its type, got {bits}, expect <={}", 8 * size),
                );
            }
            let tag: Option<Box<str>> = f.tag.map(|l| String::from_utf8_lossy(self.file.lit(l)).into());
            out.push(BitFieldMember { name: fname, ty: t, offset: offset as u32, bits: bits as u8, tag });
            offset += bits as u64;
        }
        if offset > max_bits {
            return err(
                at(lit_span),
                Category::TypeMismatch,
                format!("The total bit size of a bit_field's fields ({offset}) must fit into its backing type's ({}) bit size of {max_bits}", self.tname(bt)),
            );
        }
        // Byte order (upstream `determine_endian_kind`): booleans and one-byte types have
        // none; the others must all agree, and with the backing element.
        let endian = |c: &mut Self, t: TypeId, span: Span| -> PResult<u8> {
            if t.is_boolean() || c.size_of(t, span)? < 2 {
                return Ok(0);
            }
            // An enum by its base as written (M7: an endian-specific one).
            let t = match c.base_kind(t) {
                Some(TypeKind::Enum(e)) => e.declared,
                _ => t,
            };
            Ok(match t.core() {
                Core::EndianInt(_, crate::types::Endian::Little) => 2,
                Core::EndianInt(_, crate::types::Endian::Big) => 3,
                _ => 1,
            })
        };
        let belem = match self.base_kind(bt) {
            Some(TypeKind::Array { elem, .. }) => elem,
            _ => bt,
        };
        let (bk, bsize) = (endian(self, belem, be.span)?, self.size_of(belem, be.span)?);
        let mut kind = 0u8;
        for (f, m) in fields.iter().zip(&out) {
            let fk = endian(self, m.ty, f.name.span)?;
            let fsize = self.size_of(m.ty, f.name.span)?;
            if fk != 0 && bk != fk && fsize > 1 && bsize > 1 {
                return err(
                    at(f.name.span),
                    Category::TypeMismatch,
                    "All 'bit_field' field types must match the same endian kind as the backing type, i.e. all native, all little, or all big",
                );
            }
            if kind == 0 {
                kind = fk;
            } else if fk != 0 && kind != fk && fsize > 1 {
                return err(
                    at(f.name.span),
                    Category::TypeMismatch,
                    "All 'bit_field' field types must be of the same endian variety, i.e. all native, all little, or all big",
                );
            }
            // Vili reads and writes fields in the native byte order only.
            if fk == 3 || (bk == 3 && bsize > 1) {
                return err(at(f.name.span), Category::Unsupported, "big-endian 'bit_field' fields and backing types are not supported by Vili yet");
            }
        }
        Ok(self.out.tt.intern(TypeKind::BitField(BitFieldType { backing: bt, fields: out.into() })))
    }

    /// The structural type of a type literal. `named` is the type being declared, if any
    /// (enum member constants take it as their type).
    /// Add the names a `using` field of type `t` promotes to a struct's `scope` (upstream
    /// `populate_using_entity_scope`, M7.5): the fields of a struct (through a pointer too)
    /// or bit_field, and those of its own `using` fields in turn. A name already there is
    /// reported where it was declared first. `at_using` stands in for a declaration whose
    /// position Vili did not record.
    fn using_scope(&mut self, t: TypeId, scope: &mut Vec<(Sym, Span)>, at_using: Span, depth: u32) -> PResult<()> {
        if depth > super::limits::MAX_USING_DEPTH {
            return Ok(());
        }
        let ty = match self.base_kind(t) {
            Some(TypeKind::Pointer(p)) => p,
            _ => t,
        };
        let spans = self.field_spans.get(&ty).or_else(|| self.out.tt.base(ty).and_then(|b| self.field_spans.get(&b))).cloned();
        let members: Vec<(Sym, Option<TypeId>)> = match self.base_kind(ty) {
            Some(TypeKind::Struct(s)) => s.fields.iter().map(|f| (f.name, f.using.then_some(f.ty))).collect(),
            Some(TypeKind::BitField(bf)) => bf.fields.iter().map(|m| (m.name, None)).collect(),
            _ => return Ok(()),
        };
        for (i, (name, using)) in members.into_iter().enumerate() {
            if self.out.tt.names.get(name) == "_" {
                continue;
            }
            if let Some(&(_, first)) = scope.iter().find(|&&(s, _)| s == name) {
                return err(
                    at(first),
                    Category::Redeclared,
                    format!("'{}' is already declared in this struct, through 'using' from '{}'", self.out.tt.names.get(name), self.tname(t)),
                );
            }
            scope.push((name, spans.as_ref().and_then(|s| s.get(i).copied()).unwrap_or(at_using)));
            if let Some(ft) = using {
                self.using_scope(ft, scope, at_using, depth + 1)?;
            }
        }
        Ok(())
    }

    pub(super) fn type_lit(&mut self, i: u32, named: Option<TypeId>, lit_span: Span) -> PResult<TypeId> {
        let file = self.file;
        match &file.type_lits[i as usize] {
            TypeLit::Struct { fields, packed, raw_union, align, params, where_clauses, directives } => {
                let instance = std::mem::take(&mut self.record_body);
                if let Some(p) = params.first()
                    && !instance
                {
                    return err(at(p.name.span), Category::Unsupported, "anonymous polymorphic structs are not supported by Vili yet");
                }
                if let Some(&w) = where_clauses.first() {
                    if !instance {
                        return err(at(self.ex(w).span), Category::InvalidOp, "'where' clauses can only be used on structures with polymorphic parameters");
                    }
                    self.where_clauses(where_clauses)?;
                }
                let mut all_or_none = false;
                let (mut min_field_align, mut max_field_align) = (0, 0);
                for (n, arg) in directives {
                    match (self.nm(n), arg) {
                        // M5 (karl2d): checked by struct literals.
                        ("all_or_none", None) => all_or_none = true,
                        // M7 (core:sys/posix, core:sys/linux): upstream `ST_ALIGN`; the layout
                        // has implemented them since M3.
                        (d @ ("min_field_align" | "max_field_align"), Some(a)) => {
                            if *packed {
                                return err(at(self.ex(*a).span), Category::InvalidOp, format!("'#{d}' cannot be applied with '#packed'"));
                            }
                            let v = self.record_align_named(Some(*a), d)?;
                            if d == "min_field_align" {
                                min_field_align = v;
                            } else {
                                max_field_align = v;
                            }
                        }
                        _ => return err(at(n.span), Category::Unsupported, format!("struct directive #{} is not supported by Vili yet", self.nm(n))),
                    }
                }

                // `#raw_union #packed` is valid upstream (M5.5, `core:rexcode/isa/ppc`): every
                // field at offset 0, alignment 1.
                if let (true, Some(a)) = (*packed, align) {
                    // Upstream `ST_ALIGN`: checked before the alignment value.
                    return err(at(self.ex(*a).span), Category::InvalidOp, "'#align' cannot be applied with '#packed'");
                }
                let align_span = align.map(|a| self.ex(a).span);
                let align = self.record_align(*align)?;
                // Upstream `check_struct_type`: the three alignments must be consistent; a
                // reversed min/max pair is reported, then sorted.
                if let Some(sp) = align_span {
                    if align < min_field_align {
                        return err(at(sp), Category::InvalidOp, format!("#align({align}) is defined to be less than #min_field_align({min_field_align})"));
                    }
                    if max_field_align != 0 && align > max_field_align {
                        return err(at(sp), Category::InvalidOp, format!("#align({align}) is defined to be greater than #max_field_align({max_field_align})"));
                    }
                }
                if max_field_align != 0 && min_field_align > max_field_align {
                    return err(
                        at(lit_span),
                        Category::InvalidOp,
                        format!("#min_field_align({min_field_align}) is defined to be greater than #max_field_align({max_field_align})"),
                    );
                }
                let mut out: Vec<Field> = Vec::new();
                let mut spans: Vec<Span> = Vec::new();
                // The struct's scope as upstream builds it (`check_struct_fields`): its own
                // field names, then after each `using` field the names that field promotes
                // (`populate_using_entity_scope`), each with where it is declared.
                let mut scope: Vec<(Sym, Span)> = Vec::new();
                for StructField { names, ty, using, subtype, soa_split, tag } in fields {
                    let tag: Option<Box<str>> = tag.map(|l| String::from_utf8_lossy(self.file.lit(l)).into());
                    let t = self.resolve_type(self.ex(*ty))?;
                    if t.is_untyped() || t == TypeId::INVALID {
                        return err(at(self.ex(*ty).span), Category::TypeMismatch, "Invalid field type");
                    }
                    // `using` on a struct, or (M5) a pointer to a struct, as upstream.
                    // M7: or a `bit_field` (its fields are selected through the struct).
                    let using_ok = matches!(t.core(), Core::Struct | Core::BitField)
                        || matches!(self.base_kind(t), Some(TypeKind::Pointer(p)) if p.core() == Core::Struct);
                    if let Some(sp) = soa_split {
                        return err(at(*sp), Category::Unsupported, "'#soa_split' fields are not supported by Vili yet");
                    }
                    if (*using || *subtype) && !using_ok {
                        return err(at(names[0].span), Category::Unsupported, "'using' fields of a type other than a struct are not supported by Vili yet");
                    }
                    for n in names {
                        let fname = self.field_name(n);
                        if self.nm(n) != "_" {
                            if scope.iter().any(|&(s, _)| s == fname) {
                                return err(at(n.span), Category::Redeclared, format!("'{}' is already declared in this struct", self.nm(n)));
                            }
                            scope.push((fname, n.span));
                        }
                        out.push(Field { name: fname, ty: t, using: *using, subtype: *subtype, tag: tag.clone() });
                        spans.push(n.span);
                    }
                    if *using && let Some(n) = names.first() {
                        self.using_scope(t, &mut scope, n.span, 1)?;
                    }
                }
                let st = StructType {
                    fields: out.into(),
                    packed: *packed,
                    raw_union: *raw_union,
                    all_or_none,
                    align,
                    min_field_align,
                    max_field_align,
                    ..Default::default()
                };
                let id = self.out.tt.intern(TypeKind::Struct(st));
                self.field_spans.entry(named.unwrap_or(id)).or_insert_with(|| spans.into());
                Ok(id)
            }
            TypeLit::BitField { backing, fields } => {
                let id = self.bit_field_type(*backing, fields, lit_span)?;
                self.field_spans.entry(named.unwrap_or(id)).or_insert_with(|| fields.iter().map(|f| f.name.span).collect());
                Ok(id)
            }
            TypeLit::Union { variants, no_nil, shared_nil, align, params, where_clauses, directives } => {
                let instance = std::mem::take(&mut self.record_body);
                if let Some(p) = params.first()
                    && !instance
                {
                    return err(at(p.name.span), Category::Unsupported, "anonymous polymorphic unions are not supported by Vili yet");
                }
                if let Some(&w) = where_clauses.first() {
                    if !instance {
                        return err(at(self.ex(w).span), Category::InvalidOp, "'where' clauses can only be used on unions with polymorphic parameters");
                    }
                    self.where_clauses(where_clauses)?;
                }
                if let Some((n, _)) = directives.first() {
                    return err(at(n.span), Category::Unsupported, format!("union directive #{} is not supported by Vili yet", self.nm(n)));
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
                    return err(at(lit_span), Category::InvalidOp, "A union with #no_nil must have at least 2 variants");
                }
                let u = UnionType { variants: vs.into(), no_nil: *no_nil, shared_nil: *shared_nil, align };
                Ok(self.out.tt.intern(TypeKind::Union(u)))
            }
            TypeLit::Enum { base, fields } => {
                let mut declared: Option<TypeId> = None;
                let bt = match base {
                    Some(b) => {
                        let be = self.ex(*b);
                        let mut t = self.resolve_type(be)?;
                        // An endian-specific integer (M7; M5 refused it): values are native
                        // in registers and in that byte order in memory (`declared`).
                        if matches!(t.core(), Core::EndianInt(..)) {
                            declared = Some(t);
                            t = t.native();
                        }
                        if !t.is_integer() || t.is_untyped() {
                            return err(at(be.span), Category::TypeMismatch, format!("Base type for enumeration must be an integer, got '{}'", self.tname(t)));
                        }
                        // Invalid upstream (`check_enum_type`), reported at the enum type (M7:
                        // Vili refused it as unsupported).
                        if is_wide(t) {
                            return err(at(lit_span), Category::TypeMismatch, "Base type for enumeration cannot be a 128-bit integer");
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
                Ok(self.out.tt.intern(TypeKind::Enum(EnumType { base: bt, fields: out.into(), declared: declared.unwrap_or(bt) })))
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
                        // An endian-specific integer (M7; M5 refused it): native in registers,
                        // in that byte order in memory (`TypeTable::swapped_in_memory`).
                        let declared = t;
                        let t = if matches!(t.core(), Core::EndianInt(..)) { t.native() } else { t };
                        // An array of integers (M7.5, upstream `is_valid_bit_field_backing_type`):
                        // bit `k` is bit `k % 8` of byte `k / 8`, as for an integer on this
                        // little-endian target. Big-endian elements would number bits otherwise.
                        let array_elem = match self.base_kind(t) {
                            Some(TypeKind::Array { elem, .. }) if elem.native().is_integer() && !elem.is_untyped() => Some(elem),
                            _ => None,
                        };
                        let big = |u: TypeId| matches!(u.core(), Core::EndianInt(_, crate::types::Endian::Big));
                        if array_elem.is_some_and(big) || (big(declared) && is_wide(t)) {
                            return err(
                                at(ue.span),
                                Category::Unsupported,
                                "a bit_set backed by big-endian integers wider than 64 bits is not supported by Vili",
                            );
                        }
                        if (!t.is_integer() || t.is_untyped()) && array_elem.is_none() {
                            return err(
                                at(ue.span),
                                Category::TypeMismatch,
                                format!("Expected an underlying integer or array of integers for the bit set, got {}", self.tname(t)),
                            );
                        }
                        let bits = 8 * self.size_of(t, ue.span)? as i128;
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
                        Some(declared)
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
                if (underlying.is_none() && hi - lo >= 128) || !in_i64 {
                    return err(at(span), Category::Unsupported, "bit_sets of more than 128 bits are not supported by Vili");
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

/// An integer type, endian-specific ones included (upstream `is_type_integer`).
fn is_integer_like(t: TypeId) -> bool {
    matches!(t.core(), Core::Int(_) | Core::EndianInt(..))
}
