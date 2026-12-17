//! Built-in procedures added in M4: `raw_data`, `min`, `max`, `abs`, `clamp`, `type_of`
//! (upstream `check_builtin.cpp`, `check_builtin_procedure`).

use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
    pub(super) fn builtin_m4(&mut self, e: &Expr, b: Builtin, callee: &Expr, args: &'a [ExprId]) -> PResult<Operand> {
        let name = self.text(callee);
        match b {
            Builtin::Component(k) => {
                let [a] = args else {
                    return err(at(callee.span), Category::ArgCount, format!("'{name}' expects 1 argument, got {}", args.len()));
                };
                let a = self.ex(*a);
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                let base = self.out.tt.base(o.ty).unwrap_or(o.ty);
                let (bits, n) = match base.core() {
                    Core::Complex(b) => (b as u32 / 2, 2),
                    Core::Quaternion(b) => (b as u32 / 4, 4),
                    _ if o.ty.is_untyped() && o.ty.is_numeric() => {
                        return err(at(a.span), Category::Unsupported, format!("'{name}' of an untyped constant is not supported by Vili yet"));
                    }
                    _ => {
                        let what = if k < 2 { "complex or quaternion" } else { "quaternion" };
                        return err(at(a.span), Category::InvalidOp, format!("Expected a {what} value for '{name}', got '{}'", self.tname(o.ty)));
                    }
                };
                if k as u32 >= n {
                    return err(at(a.span), Category::InvalidOp, format!("Expected a quaternion value for '{name}', got '{}'", self.tname(o.ty)));
                }
                let t = match bits {
                    16 => TypeId::F16,
                    32 => TypeId::F32,
                    _ => TypeId::F64,
                };
                Ok(Operand::value(t, None))
            }
            Builtin::RawData => {
                let [a] = args else {
                    return err(at(callee.span), Category::ArgCount, format!("'{name}' expects 1 argument, got {}", args.len()));
                };
                let a = self.ex(*a);
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                let t = if o.ty == TypeId::UNTYPED_STRING {
                    self.convert(a, &o, TypeId::STRING, "built-in procedure")?;
                    TypeId::STRING
                } else {
                    o.ty
                };
                let elem = match self.base_kind(t) {
                    Some(TypeKind::Slice(el)) | Some(TypeKind::DynArray(el)) => el,
                    Some(TypeKind::Pointer(p)) => match self.base_kind(p) {
                        Some(TypeKind::Array { elem, .. }) => elem,
                        _ => return err(at(a.span), Category::InvalidOp, format!("Invalid argument for 'raw_data': '{}'", self.text(a))),
                    },
                    _ if t.core() == Core::String => TypeId::int(IntTy::U8),
                    _ if t.core() == Core::String16 => TypeId::int(IntTy::U16),
                    _ => {
                        return err(
                            at(a.span),
                            Category::InvalidOp,
                            format!("Invalid argument for 'raw_data': '{}' of type '{}'", self.text(a), self.tname(t)),
                        );
                    }
                };
                let r = self.out.tt.multi_pointer(elem);
                Ok(Operand::value(r, None))
            }
            Builtin::Min | Builtin::Max => {
                if args.is_empty() {
                    return err(at(callee.span), Category::ArgCount, format!("'{name}' expects at least 1 argument"));
                }
                if args.len() == 1 {
                    // `min(T)`: the smallest value of an ordered type.
                    let a = self.ex(args[0]);
                    let t = self.resolve_type(a)?;
                    return self.type_bound(a, t, b == Builtin::Min);
                }
                let mut ops = Vec::new();
                for &a in args {
                    let a = self.ex(a);
                    let o = self.expr(a, None)?;
                    self.expect_value(a, &o)?;
                    if !(o.ty.is_numeric() || o.ty.core() == Core::String || o.ty == TypeId::UNTYPED_STRING || o.ty.core() == Core::Enum) {
                        return err(at(a.span), Category::InvalidOp, format!("Expected an ordered type for '{name}', got '{}'", self.tname(o.ty)));
                    }
                    if is_wide(o.ty) {
                        return no_wide(a.span, &format!("'{name}'"));
                    }
                    ops.push((a, o));
                }
                // The common type, untyped constants converting to the typed operand.
                let mut t = ops[0].1.ty;
                for (_, o) in &ops[1..] {
                    if t.is_untyped() && (!o.ty.is_untyped() || o.ty.untyped_rank() > t.untyped_rank()) {
                        t = o.ty;
                    }
                }
                for (a, o) in &ops {
                    // Untyped constants of a lower rank are compared as the higher one
                    // (`max(1, 2.5)` is an untyped float; M5.5).
                    if o.ty != t && !(t.is_untyped() && o.ty.is_untyped()) {
                        self.convert(a, o, t, "built-in procedure")?;
                    }
                }
                if ops.iter().all(|(a, o)| self.out.const_of(a.id).is_some() || o.val.is_some()) {
                    let vals: Vec<ConstVal> = ops
                        .iter()
                        .map(|(a, o)| {
                            let v = self.out.const_of(a.id).cloned().or(o.val.clone()).unwrap();
                            if o.ty != t && o.ty.is_untyped() && t.is_untyped() { self.coerce_untyped(&v, o.ty, t) } else { v }
                        })
                        .collect();
                    let mut best = vals[0].clone();
                    for v in &vals[1..] {
                        let less = const_less(v, &best);
                        if (b == Builtin::Min && less) || (b == Builtin::Max && const_less(&best, v)) {
                            best = v.clone();
                        }
                    }
                    return Ok(Operand::value(t, Some(best)));
                }
                if t.is_untyped() {
                    t = t.default_type();
                }
                Ok(Operand::value(t, None))
            }
            Builtin::Abs => {
                let [a] = args else {
                    return err(at(callee.span), Category::ArgCount, format!("'{name}' expects 1 argument, got {}", args.len()));
                };
                let a = self.ex(*a);
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                // M5.5 (found by `--check-all` in `base:runtime`): `f16`, endian and complex
                // values are numeric upstream; Vili does not implement `abs` of them.
                if o.ty.core() == Core::F16 || o.ty.is_endian() || o.ty.is_complex_like() {
                    return err(at(a.span), Category::Unsupported, format!("'abs' of '{}' values is not supported by Vili yet", self.tname(o.ty)));
                }
                if !o.ty.is_numeric() {
                    return err(at(a.span), Category::InvalidOp, format!("Expected a numeric type for 'abs', got '{}'", self.tname(o.ty)));
                }
                let v = self.out.const_of(a.id).cloned().or(o.val.clone());
                if let Some(v) = v {
                    let r = match v {
                        ConstVal::Int(i) => ConstVal::Int(if i < BigInt::zero() { i.neg() } else { i }),
                        ConstVal::Float(f) => ConstVal::Float(FVal::F64(f.to_f64().abs())),
                        v => v,
                    };
                    return Ok(Operand::value(o.ty, Some(r)));
                }
                Ok(Operand::value(o.ty, None))
            }
            Builtin::Clamp => {
                if args.len() != 3 {
                    return err(at(callee.span), Category::ArgCount, format!("'{name}' expects 3 arguments, got {}", args.len()));
                }
                let x = self.ex(args[0]);
                let xo = self.expr(x, None)?;
                self.expect_value(x, &xo)?;
                if is_wide(xo.ty) {
                    return no_wide(x.span, "'clamp'");
                }
                let mut t = xo.ty;
                let mut ops = vec![(x, xo)];
                for &a in &args[1..] {
                    let a = self.ex(a);
                    let o = self.expr(a, if t.is_untyped() { None } else { Some(t) })?;
                    self.expect_value(a, &o)?;
                    if t.is_untyped() && (!o.ty.is_untyped() || o.ty.untyped_rank() > t.untyped_rank()) {
                        t = o.ty;
                    }
                    ops.push((a, o));
                }
                for (a, o) in &ops {
                    // As `min`/`max`: untyped constants of a lower rank are compared as the
                    // higher one (`clamp(3, 0.5, 2)` is an untyped float; M5.5).
                    if o.ty != t && !(t.is_untyped() && o.ty.is_untyped()) {
                        self.convert(a, o, t, "built-in procedure")?;
                    }
                }
                if ops.iter().all(|(a, o)| self.out.const_of(a.id).is_some() || o.val.is_some()) {
                    let v: Vec<ConstVal> = ops
                        .iter()
                        .map(|(a, o)| {
                            let v = self.out.const_of(a.id).cloned().or(o.val.clone()).unwrap();
                            if o.ty != t && o.ty.is_untyped() && t.is_untyped() { self.coerce_untyped(&v, o.ty, t) } else { v }
                        })
                        .collect();
                    let r = if const_less(&v[0], &v[1]) {
                        v[1].clone()
                    } else if const_less(&v[2], &v[0]) {
                        v[2].clone()
                    } else {
                        v[0].clone()
                    };
                    return Ok(Operand::value(t, Some(r)));
                }
                let _ = e;
                Ok(Operand::value(if t.is_untyped() { t.default_type() } else { t }, None))
            }
            Builtin::TypeOf => {
                let [a] = args else {
                    return err(at(callee.span), Category::ArgCount, format!("'{name}' expects 1 argument, got {}", args.len()));
                };
                let a = self.ex(*a);
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                // Upstream: an untyped operand (a constant, or a comparison) has no type here
                // (M5.5: Vili used its default type).
                if o.ty.is_untyped() || (o.ty == TypeId::BOOL && self.untyped_bool_expr(a)) {
                    let what = if o.ty.is_untyped() { self.tname(o.ty) } else { "untyped bool".to_string() };
                    return err(at(a.span), Category::InvalidOp, format!("'type_of' of {what} cannot be determined"));
                }
                let t = o.ty;
                Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false })
            }
            Builtin::TypeidOf => {
                let [a] = args else {
                    return err(at(callee.span), Category::ArgCount, format!("'{name}' expects 1 argument, got {}", args.len()));
                };
                let a = self.ex(*a);
                let t = self.resolve_type(a)?;
                self.need_type_info(t);
                Ok(Operand::value(TypeId::TYPEID, Some(ConstVal::Typeid(t))))
            }
            Builtin::TypeInfoOf => {
                // `type_info_of(T)`, or `type_info_of(id)` for a typeid value (through
                // `runtime.__type_info_of`).
                let [a] = args else {
                    return err(at(callee.span), Category::ArgCount, format!("'{name}' expects 1 argument, got {}", args.len()));
                };
                let ti = self.runtime_type("Type_Info", callee.span)?;
                let pt = self.out.tt.pointer(ti);
                let ae = self.ex(*a);
                let op = self.expr(ae, Some(TypeId::TYPEID))?;
                let t = match (&op.kind, &op.val) {
                    (OpKind::TypeExpr(t), _) => Some(*t),
                    (_, Some(ConstVal::Typeid(t))) => Some(*t),
                    _ => None,
                };
                match t {
                    Some(t) => {
                        self.need_type_info(t);
                        self.out.type_info_consts.insert(self.out.key(e.id.0), t);
                    }
                    None => {
                        self.convert(ae, &op, TypeId::TYPEID, "argument")?;
                        self.runtime_proc("__type_info_of", callee.span)?;
                    }
                }
                Ok(Operand::value(pt, None))
            }
            _ => unreachable!(),
        }
    }

    /// `min(T)` / `max(T)`.
    fn type_bound(&mut self, a: &Expr, t: TypeId, min: bool) -> PResult<Operand> {
        if let Some(i) = t.int_ty() {
            let v = if min { i.min() } else { i.max() };
            return Ok(Operand::value(t, Some(ConstVal::Int(v))));
        }
        match t.core() {
            // An endian-specific integer: its integer's bounds (M5.5: `max(u128be)` in
            // `core:encoding/json`).
            Core::EndianInt(i, _) => Ok(Operand::value(t, Some(ConstVal::Int(if min { i.min() } else { i.max() })))),
            Core::F32 => Ok(Operand::value(t, Some(ConstVal::Float(FVal::F64(if min { -(f32::MAX as f64) } else { f32::MAX as f64 }))))),
            Core::F64 => Ok(Operand::value(t, Some(ConstVal::Float(FVal::F64(if min { -f64::MAX } else { f64::MAX }))))),
            Core::Enum => {
                let Some(TypeKind::Enum(en)) = self.base_kind(t) else { unreachable!() };
                let v = if min { en.fields.iter().map(|f| f.1).min() } else { en.fields.iter().map(|f| f.1).max() };
                Ok(Operand::value(t, Some(ConstVal::Int(BigInt::from_i128(v.unwrap_or(0))))))
            }
            // Ordered types Vili does not support yet (M5.5: `min(f16)` in tests/core/math/ease).
            Core::F16 | Core::EndianFloat(..) => {
                err(at(a.span), Category::Unsupported, format!("'{}' of '{}' is not supported by Vili yet", if min { "min" } else { "max" }, self.tname(t)))
            }
            _ => err(at(a.span), Category::InvalidOp, format!("Expected an ordered type, got '{}'", self.tname(t))),
        }
    }
}

/// `a < b` for two constants of one (ordered) type.
fn const_less(a: &ConstVal, b: &ConstVal) -> bool {
    match (a, b) {
        (ConstVal::Int(x), ConstVal::Int(y)) => x < y,
        (ConstVal::Float(x), ConstVal::Float(y)) => x.to_f64() < y.to_f64(),
        (ConstVal::Int(x), ConstVal::Float(y)) => x.to_f64() < y.to_f64(),
        (ConstVal::Float(x), ConstVal::Int(y)) => x.to_f64() < y.to_f64(),
        (ConstVal::Str(x), ConstVal::Str(y)) => x < y,
        _ => false,
    }
}
