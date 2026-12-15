//! Procedure resolution and call checking: direct calls, procedure groups, built-in
//! procedures and conversions.

use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
    pub(super) fn call(&mut self, e: &Expr, callee: &Expr, args: &'a [ExprId]) -> PResult<Operand> {
        let cop = self.expr(callee, None)?;
        match cop.kind {
            OpKind::TypeExpr(t) => {
                if args.len() != 1 {
                    return err(at(callee.span), Category::ArgCount, format!("Type conversion to '{}' expects exactly 1 argument", self.tname(t)));
                }
                self.out.set_call(e.id, CallTarget::Convert(t));
                return self.conversion(e, t, self.ex(args[0]));
            }
            OpKind::Builtin(b) => {
                self.out.set_call(e.id, CallTarget::Builtin(b));
                return self.builtin_call(e, b, callee, args);
            }
            OpKind::ProcRef => {}
            _ => return err(at(callee.span), Category::InvalidOp, format!("'{}' is not a procedure", self.text(callee))),
        }
        let ExprKind::Ident(_) = strip_parens(self.file, callee).kind else {
            return err(at(callee.span), Category::Unsupported, "indirect calls are not supported by Vili (M1 subset)");
        };
        let sym = self.out.ident(strip_parens(self.file, callee).id).unwrap();
        let pid = match &self.out.syms[sym].kind {
            SymKind::Proc(pid) => *pid,
            SymKind::ProcGroup(pids) => {
                let pids = pids.clone();
                self.resolve_group(callee, &pids, args)?
            }
            _ => unreachable!(),
        };
        self.out.set_call(e.id, CallTarget::Proc(pid));
        let p = self.out.procs[pid].clone();
        if args.len() < p.params.len() {
            let missing = &p.param_names[args.len()];
            return err(
                at(callee.span),
                Category::ArgCount,
                format!("Parameter '{missing}' of type '{}' is missing in procedure call", self.tname(p.params[args.len()])),
            );
        }
        if args.len() > p.params.len() && !p.c_vararg {
            return err(
                at(callee.span),
                Category::ArgCount,
                format!("Too many arguments for '{}', expected {} arguments, got {}", p.name, p.params.len(), args.len()),
            );
        }
        for (i, &a) in args.iter().enumerate() {
            let a = self.ex(a);
            if let Some(&pt) = p.params.get(i) {
                let o = self.expr(a, Some(pt))?;
                self.expect_value(a, &o)?;
                self.convert(a, &o, pt, "procedure argument")?;
            } else {
                // C variadic argument: untyped constants take their default type
                // (an untyped string becomes a cstring); the lowering applies C promotions.
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                if o.ty == TypeId::UNTYPED_STRING {
                    return err(
                        at(a.span),
                        Category::Unsupported,
                        "string literals as #c_vararg arguments (passed as an Odin 'string') are not supported by Vili (M1 subset)",
                    );
                }
                let t = self.default_type_of(a, &o)?;
                if !matches!(
                    t.core(),
                    Core::Int(_) | Core::Bool | Core::F32 | Core::F64 | Core::Cstring | Core::Rawptr | Core::Pointer | Core::MultiPointer | Core::Enum
                ) {
                    return err(at(a.span), Category::Unsupported, format!("#c_vararg arguments of type '{}' are not supported by Vili", self.tname(t)));
                }
                self.convert(a, &o, t, "procedure argument")?;
            }
        }
        Ok(match p.results.len() {
            0 => Operand { ty: TypeId::INVALID, val: None, kind: OpKind::NoValue, addr: false },
            1 => Operand::value(p.results[0], None),
            _ => Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Tuple(p.results.clone().into()), addr: false },
        })
    }

    /// Pick the member of a procedure group a call refers to (upstream
    /// `check_call_arguments_proc_group`, simplified): every argument must be assignable to
    /// the parameter; exact type matches score higher than conversions of untyped constants.
    fn resolve_group(&mut self, callee: &Expr, pids: &[usize], args: &'a [ExprId]) -> PResult<usize> {
        let mut ops = Vec::new();
        for &a in args {
            let a = self.ex(a);
            let o = self.expr(a, None)?;
            self.expect_value(a, &o)?;
            ops.push((a, o));
        }
        let mut best: Vec<(usize, u32)> = Vec::new();
        for &pid in pids {
            let p = &self.out.procs[pid];
            if p.params.len() != args.len() || p.c_vararg {
                continue;
            }
            let params = p.params.clone();
            let mut score = 0u32;
            let mut ok = true;
            for ((a, o), &pt) in ops.iter().zip(&params) {
                if o.ty == pt {
                    score += 3;
                } else if o.ty.is_untyped() && o.val.is_some() && self.represent(a, o.val.as_ref().unwrap(), o.ty, pt, false).is_ok() {
                    score += if o.ty.default_type() == pt { 2 } else { 1 };
                } else if (o.ty == TypeId::UNTYPED_NIL && TypeTable::nillable(pt.core())) || (!o.ty.is_untyped() && self.implicitly(o.ty, pt)) {
                    score += 1;
                } else {
                    ok = false;
                    break;
                }
            }
            if ok {
                best.push((pid, score));
            }
        }
        let Some(max) = best.iter().map(|b| b.1).max() else {
            let tys: Vec<String> = ops.iter().map(|(_, o)| self.tname(o.ty)).collect();
            return err(
                at(callee.span),
                Category::TypeMismatch,
                format!("No procedures or ambiguous call for procedure group '{}' that match with the given arguments ({})", self.text(callee), tys.join(", ")),
            );
        };
        let top: Vec<usize> = best.iter().filter(|b| b.1 == max).map(|b| b.0).collect();
        if top.len() > 1 {
            return err(
                at(callee.span),
                Category::TypeMismatch,
                format!("Ambiguous procedure group call '{}' that match with the given arguments", self.text(callee)),
            );
        }
        Ok(top[0])
    }

    /// The operand of `size_of`/`align_of`/`len`...: a type or a value.
    fn type_or_value(&mut self, a: &Expr) -> PResult<(TypeId, Operand)> {
        let o = self.expr(a, None)?;
        match o.kind {
            OpKind::TypeExpr(t) => Ok((t, o)),
            _ => {
                self.expect_value(a, &o)?;
                let t = if o.ty.is_untyped() { self.default_type_of(a, &o)? } else { o.ty };
                if o.ty.is_untyped() {
                    self.convert(a, &o, t, "built-in procedure")?;
                }
                Ok((t, o))
            }
        }
    }

    fn builtin_call(&mut self, e: &Expr, b: Builtin, callee: &Expr, args: &'a [ExprId]) -> PResult<Operand> {
        let name = self.text(callee);
        let want = match b {
            Builtin::OffsetOf => 2,
            _ => 1,
        };
        if args.len() != want && !(b == Builtin::OffsetOf && args.len() == 1) {
            return err(
                at(callee.span),
                Category::ArgCount,
                format!("'{name}' expects {want} argument{}, got {}", if want == 1 { "" } else { "s" }, args.len()),
            );
        }
        let a0 = self.ex(args[0]);
        let int = TypeId::int(IntTy::Int);
        let untyped = |v: u64| Operand::value(TypeId::UNTYPED_INT, Some(ConstVal::Int(BigInt::from_i128(v as i128))));
        match b {
            Builtin::SizeOf | Builtin::AlignOf => {
                let (t, _) = self.type_or_value(a0)?;
                let l = self.layout_of(t, a0.span)?;
                Ok(untyped(if b == Builtin::SizeOf { l.size } else { l.align }))
            }
            Builtin::OffsetOf => {
                // `offset_of(T, field)` or `offset_of(value.field)`.
                let (st, fname, span) = if args.len() == 2 {
                    let t = self.resolve_type(a0)?;
                    let f = self.ex(args[1]);
                    let ExprKind::Ident(fsym) = f.kind else {
                        return err(at(f.span), Category::TypeMismatch, "Expected a field name for 'offset_of'");
                    };
                    (t, self.sym_str(fsym).to_string(), f.span)
                } else {
                    let ExprKind::Selector { x, name } = strip_parens(self.file, a0).kind else {
                        return err(at(a0.span), Category::TypeMismatch, "Expected a selector expression for 'offset_of'");
                    };
                    let xo = self.expr(self.ex(x), None)?;
                    (xo.ty, self.nm(&name).to_string(), name.span)
                };
                let Some((idx, _)) = self.struct_field(st, &fname) else {
                    return err(at(span), Category::Undeclared, format!("'{}' has no field named '{fname}'", self.tname(st)));
                };
                self.layout_of(st, span)?;
                let offs = self.out.tt.field_offsets(st).map_err(|_| Diag::new(at(span), Category::InvalidOp, "Type is not complete here"))?;
                Ok(untyped(offs[idx as usize]))
            }
            Builtin::Len | Builtin::Cap => {
                let o = self.expr(a0, None)?;
                self.expect_value(a0, &o)?;
                if o.ty == TypeId::UNTYPED_STRING {
                    let Some(ConstVal::Str(s)) = &o.val else { unreachable!() };
                    let n = s.len() as u64;
                    self.set_final(a0, TypeId::STRING, o.val.clone());
                    if b == Builtin::Cap {
                        return err(at(callee.span), Category::InvalidOp, format!("Invalid argument for 'cap': '{}'", self.text(a0)));
                    }
                    return Ok(Operand::value(int, Some(ConstVal::Int(BigInt::from_i128(n as i128)))));
                }
                let t = self.deref_array(o.ty);
                match self.base_kind(t) {
                    Some(TypeKind::Array { len, .. }) => Ok(Operand::value(int, Some(ConstVal::Int(BigInt::from_i128(len as i128))))),
                    Some(TypeKind::Slice(_)) => Ok(Operand::value(int, None)),
                    _ if t.core() == Core::String && b == Builtin::Len => {
                        if let Some(ConstVal::Str(s)) = &o.val {
                            return Ok(Operand::value(int, Some(ConstVal::Int(BigInt::from_i128(s.len() as i128)))));
                        }
                        Ok(Operand::value(int, None))
                    }
                    _ if t.core() == Core::Cstring => err(at(a0.span), Category::Unsupported, "'len' of a cstring is not supported by Vili yet"),
                    _ => err(at(e.span), Category::InvalidOp, format!("Invalid argument for '{name}': '{}' of type '{}'", self.text(a0), self.tname(o.ty))),
                }
            }
            Builtin::Card => {
                let o = self.expr(a0, None)?;
                self.expect_value(a0, &o)?;
                if o.ty.core() != Core::BitSet {
                    return err(at(a0.span), Category::InvalidOp, format!("Expected a bit_set for 'card', got '{}'", self.tname(o.ty)));
                }
                if let Some(ConstVal::Int(v)) = &o.val {
                    let n = v.to_i128().map_or(0, |v| (v as u128 as u64).count_ones());
                    return Ok(Operand::value(int, Some(ConstVal::Int(BigInt::from_i128(n as i128)))));
                }
                let _ = e;
                Ok(Operand::value(int, None))
            }
        }
    }

    /// `T` itself, or the array `T` points to (`len(p)` for `p: ^[N]E`).
    pub(super) fn deref_array(&self, t: TypeId) -> TypeId {
        if let Some(TypeKind::Pointer(inner)) = self.base_kind(t)
            && inner.core() == Core::Array
        {
            return inner;
        }
        t
    }

    /// The underlying type's kind (None for predeclared types and unresolved names).
    pub(super) fn base_kind(&self, t: TypeId) -> Option<TypeKind> {
        if t.is_predeclared() {
            return None;
        }
        let b = self.out.tt.base(t)?;
        match self.out.tt.kind(b) {
            TypeKind::Predeclared => None,
            k => Some(k.clone()),
        }
    }

    /// A struct (or raw union) field by name: index and type.
    pub(super) fn struct_field(&self, t: TypeId, name: &str) -> Option<(u32, TypeId)> {
        let Some(TypeKind::Struct(st)) = self.base_kind(t) else { return None };
        let sym = self.out.tt.names.lookup(name)?;
        st.fields.iter().position(|f| f.name == sym && name != "_").map(|i| (i as u32, st.fields[i].ty))
    }
}
