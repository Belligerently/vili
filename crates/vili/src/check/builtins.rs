//! Built-in procedures added in M4: `raw_data`, `min`, `max`, `abs`, `clamp`, `type_of`
//! (upstream `check_builtin.cpp`, `check_builtin_procedure`).

use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
    pub(super) fn builtin_m4(&mut self, e: &Expr, b: Builtin, callee: &Expr, args: &'a [ExprId]) -> PResult<Operand> {
        let name = self.text(callee);
        match b {
            Builtin::Swizzle => unreachable!("checked by `swizzle_builtin`"),
            Builtin::ExpandValues => unreachable!("checked by `expand_values`"),
            // `conj(x)` (M7, upstream `BuiltinProc_conj`): a complex or quaternion value with
            // its imaginary parts negated. Vili has no complex constants, so it is a run-time
            // value; element-wise `conj` of arrays and matrices is not implemented.
            Builtin::Conj => {
                let [a] = args else {
                    return err(at(callee.span), Category::ArgCount, format!("'{name}' expects 1 argument, got {}", args.len()));
                };
                let a = self.ex(*a);
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                match o.ty.core() {
                    Core::Complex(_) | Core::Quaternion(_) if !o.ty.is_untyped() => Ok(Operand::value(o.ty, None)),
                    _ if o.ty.is_untyped() && o.ty.is_numeric() => {
                        err(at(a.span), Category::Unsupported, format!("'{name}' of an untyped constant is not supported by Vili yet"))
                    }
                    Core::Array | Core::EnumArray if matches!(self.base_kind(o.ty), Some(TypeKind::Array { elem, .. } | TypeKind::EnumArray { elem, .. }) if elem.is_complex_like()) => {
                        err(at(a.span), Category::Unsupported, format!("element-wise '{name}' is not supported by Vili yet"))
                    }
                    _ => err(at(e.span), Category::InvalidOp, format!("Expected a complex or quaternion, got '{}'", self.tname(o.ty))),
                }
            }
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
                    // Upstream: a pointer to an array, an enumerated array or (M7) a
                    // `[dynamic; N]T`, whose inline data starts at its address.
                    Some(TypeKind::Pointer(p)) => match self.base_kind(p) {
                        Some(TypeKind::Array { elem, .. } | TypeKind::EnumArray { elem, .. } | TypeKind::FixedDynArray { elem, .. }) => elem,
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
                    // Endian-specific integers are ordered upstream (M7, core:image/bmp).
                    let endian_int = matches!(o.ty.core(), Core::EndianInt(i, _) if !i.is_wide());
                    if !(o.ty.is_numeric() || endian_int || o.ty.core() == Core::String || o.ty == TypeId::UNTYPED_STRING || o.ty.core() == Core::Enum) {
                        return err(at(a.span), Category::InvalidOp, format!("Expected an ordered type for '{name}', got '{}'", self.tname(o.ty)));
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
                // Complex and quaternion values (M7, core:math/cmplx): their magnitude, through
                // the runtime's `abs_complex*`/`abs_quaternion*` as upstream.
                if o.ty.is_complex_like() && o.val.is_none() {
                    let (name, ft) = match o.ty.core() {
                        Core::Complex(32) => ("abs_complex32", TypeId::F16),
                        Core::Complex(64) => ("abs_complex64", TypeId::F32),
                        Core::Complex(_) => ("abs_complex128", TypeId::F64),
                        Core::Quaternion(64) => ("abs_quaternion64", TypeId::F16),
                        Core::Quaternion(128) => ("abs_quaternion128", TypeId::F32),
                        _ => ("abs_quaternion256", TypeId::F64),
                    };
                    self.runtime_proc(name, a.span)?;
                    return Ok(Operand::value(ft, None));
                }
                // M5.5 (found by `--check-all` in `base:runtime`): `f16` and endian values are
                // numeric upstream; Vili does not implement `abs` of them.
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

impl<'a> Checker<'a> {
    /// `complex(re, im)` / `quaternion(w = .., x = .., y = .., z = ..)` (M7, upstream
    /// `check_builtin_procedure`): untyped arguments take the type of the first typed one;
    /// all must then be the same non-endian float type, which picks the result type (a
    /// complex or quaternion hint of the same element type is adopted). With only untyped
    /// arguments upstream makes a constant; Vili makes a value of the hinted type, else
    /// `complex128`/`quaternion256`, and has no complex constants.
    pub(super) fn complex_builtin(&mut self, e: &Expr, b: Builtin, callee: &Expr, args: &'a [ExprId], hint: Option<TypeId>) -> PResult<Operand> {
        let name = self.text(callee).to_string();
        let want = if b == Builtin::Complex { 2 } else { 4 };
        if args.len() != want {
            let few = if args.len() < want { "Too few" } else { "Too many" };
            let close = close_paren(e.span);
            return err(close, Category::ArgCount, format!("{few} arguments for '{name}', expected {want}, got {}", args.len()));
        }
        // The argument expressions in component order (complex: real, imag; quaternion:
        // x, y, z, w as upstream's `xyzw`), and each one's component (0 real, 1 i, 2 j, 3 k).
        let mut parts: Vec<Option<(ExprId, u32)>> = vec![None; want];
        if b == Builtin::Complex {
            for (k, &a) in args.iter().enumerate() {
                if let ExprKind::FieldValue { .. } = self.ex(a).kind {
                    return err(at(self.ex(a).span), Category::Syntax, format!("'{name}' does not support named arguments"));
                }
                parts[k] = Some((a, k as u32));
            }
        } else {
            let first_named = matches!(self.ex(args[0]).kind, ExprKind::FieldValue { .. });
            for &a in args {
                if matches!(self.ex(a).kind, ExprKind::FieldValue { .. }) != first_named {
                    return err(
                        at(self.ex(a).span),
                        Category::Syntax,
                        format!("Mixture of 'field = value' and value elements in the procedure call '{name}' is not allowed"),
                    );
                }
            }
            if !first_named {
                return err(at(e.span), Category::InvalidOp, format!("'{name}' requires that all arguments are named (w, x, y, z; or real, imag, jmag, kmag)"));
            }
            let mut style = [0u8; 4];
            for &a in args {
                let ExprKind::FieldValue { field, value } = self.ex(a).kind else { unreachable!() };
                let fe = self.ex(field);
                let ExprKind::Ident(sym) = fe.kind else {
                    return err(at(fe.span), Category::Syntax, "Expected an identifier for field argument");
                };
                let fname = self.sym_str(sym).to_string();
                let (index, st) = match fname.as_str() {
                    "x" => (0, 1),
                    "y" => (1, 1),
                    "z" => (2, 1),
                    "w" => (3, 1),
                    "imag" => (0, 2),
                    "jmag" => (1, 2),
                    "kmag" => (2, 2),
                    "real" => (3, 2),
                    _ => {
                        return err(
                            at(fe.span),
                            Category::Undeclared,
                            format!("Unknown name for '{name}', expected (w, x, y, z; or real, imag, jmag, kmag), got '{fname}'"),
                        );
                    }
                };
                if style[index] != 0 {
                    return err(at(fe.span), Category::Redeclared, format!("Previously assigned field: '{fname}'"));
                }
                style[index] = st;
                // Components: 0 real, 1 i, 2 j, 3 k.
                parts[index] = Some((value, (index as u32 + 1) % 4));
            }
            if style.iter().any(|&s| s != style[0]) {
                return err(at(e.span), Category::InvalidOp, format!("Mixture of xyzw and real/etc is not allowed with '{name}'"));
            }
        }
        let parts: Vec<(ExprId, u32)> = parts.into_iter().map(|p| p.expect("every component set")).collect();
        let mut ops = Vec::with_capacity(want);
        for &(a, _) in &parts {
            let ae = self.ex(a);
            let o = self.expr(ae, None)?;
            self.expect_value(ae, &o)?;
            ops.push(o);
        }
        // All constant: upstream makes every argument an untyped float (a constant result).
        let all_const = ops.iter().all(|o| o.val.is_some());
        let typed = if all_const { None } else { ops.iter().map(|o| o.ty).find(|t| !t.is_untyped()) };
        let hinted = hint.and_then(|h| match self.out.tt.base(h).unwrap_or(h).core() {
            Core::Complex(bits) if b == Builtin::Complex => Some(bits as u32 / 2),
            Core::Quaternion(bits) if b == Builtin::Quaternion => Some(bits as u32 / 4),
            _ => None,
        });
        let ft = match typed {
            Some(t) => t,
            None => match hinted {
                Some(16) => TypeId::F16,
                Some(32) => TypeId::F32,
                _ => TypeId::F64,
            },
        };
        if let Some(t) = typed
            && ops.iter().any(|o| !o.ty.is_untyped() && !self.out.tt.identical(o.ty, t))
        {
            let msg = if b == Builtin::Complex {
                format!("Mismatched types to 'complex', '{}' vs '{}'", self.tname(ops[0].ty), self.tname(ops[1].ty))
            } else {
                format!(
                    "Mismatched types to 'quaternion', 'w={}' vs 'x={}' vs 'y={}' vs 'z={}'",
                    self.tname(ops[3].ty),
                    self.tname(ops[0].ty),
                    self.tname(ops[1].ty),
                    self.tname(ops[2].ty)
                )
            };
            return err(at(e.span), Category::TypeMismatch, msg);
        }
        for (k, &(a, _)) in parts.iter().enumerate() {
            let ae = self.ex(a);
            if ops[k].ty.is_untyped() {
                self.convert(ae, &ops[k], ft, &name)?;
            } else if all_const && !matches!(ops[k].ty.core(), Core::F16 | Core::F32 | Core::F64) {
                return err(at(e.span), Category::TypeMismatch, format!("Arguments have type '{}', expected a floating point", self.tname(ops[k].ty)));
            }
        }
        if !matches!(ft.core(), Core::F16 | Core::F32 | Core::F64) {
            if ft.is_endian() {
                return err(
                    at(e.span),
                    Category::TypeMismatch,
                    format!("Arguments with a specified endian are not allow, expected a normal floating point, got '{}'", self.tname(ft)),
                );
            }
            return err(at(e.span), Category::TypeMismatch, format!("Arguments have type '{}', expected a floating point", self.tname(ft)));
        }
        let bits: u16 = match ft.core() {
            Core::F16 => 16,
            Core::F32 => 32,
            _ => 64,
        };
        let mut t = if b == Builtin::Complex { TypeId::extra(Core::Complex(2 * bits as u8)) } else { TypeId::extra(Core::Quaternion(4 * bits)) };
        if let Some(h) = hint
            && self.out.tt.identical(self.out.tt.base(h).unwrap_or(h), t)
        {
            t = h;
        }
        Ok(Operand::value(t, None))
    }
}
