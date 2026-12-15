//! Compile-time directives (M4): `#assert`, `#panic`, `#config`, `#defined`, `#file`,
//! `#line`, `#procedure`, following the official compiler (dev-2026-12,
//! `check_builtin.cpp` `check_builtin_procedure_directive`, `check_expr.cpp`).

use super::*;

impl<'a> Checker<'a> {
    pub(super) fn directive_expr(&mut self, e: &Expr, name: &Name, args: &[ExprId]) -> PResult<Operand> {
        let dname = self.nm(name).to_string();
        match dname.as_str() {
            "assert" => {
                if args.is_empty() || args.len() > 2 {
                    return err(at(e.span), Category::ArgCount, "'#assert' expects either 1 or 2 arguments");
                }
                let a0 = self.ex(args[0]);
                let o = self.expr(a0, None)?;
                let Some(ConstVal::Bool(ok)) = o.val.filter(|_| o.ty.is_boolean()) else {
                    return err(at(a0.span), Category::InvalidOp, format!("'{}' is not a constant boolean", self.text(a0)));
                };
                if args.len() == 2 {
                    let a1 = self.ex(args[1]);
                    let m = self.expr(a1, None)?;
                    if !matches!(m.val, Some(ConstVal::Str(_))) {
                        return err(at(a1.span), Category::InvalidOp, format!("'{}' is not a constant string", self.text(a1)));
                    }
                }
                if !ok {
                    let msg = match args.get(1) {
                        Some(&m) => format!("Compile time assertion: {} ({})", self.text(a0), self.text(self.ex(m))),
                        None => format!("Compile time assertion: {}", self.text(a0)),
                    };
                    return err(at(e.span), Category::InvalidOp, msg);
                }
                Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(true))))
            }
            "panic" => {
                let msg = match args.first() {
                    Some(&a) => {
                        let o = self.expr(self.ex(a), None)?;
                        match o.val {
                            Some(ConstVal::Str(s)) => String::from_utf8_lossy(&s).into_owned(),
                            _ => self.text(self.ex(a)),
                        }
                    }
                    None => String::new(),
                };
                err(at(e.span), Category::InvalidOp, format!("Compile time panic: {msg}"))
            }
            "config" => {
                // `#config(NAME, default)`: Vili has no `-define`, so the default is used.
                let [n, d] = args else {
                    return err(at(e.span), Category::ArgCount, "'#config' expects 2 arguments");
                };
                if !matches!(self.ex(*n).kind, ExprKind::Ident(_)) {
                    return err(at(self.ex(*n).span), Category::InvalidOp, "'#config' expects an identifier as its first argument");
                }
                let d = self.ex(*d);
                let o = self.expr(d, None)?;
                if o.val.is_none() {
                    return err(at(d.span), Category::InvalidOp, format!("'#config' default value must be a constant: '{}'", self.text(d)));
                }
                Ok(o)
            }
            "defined" => {
                let [a] = args else {
                    return err(at(e.span), Category::ArgCount, "'#defined' expects 1 argument");
                };
                let defined = self.is_defined(self.ex(*a));
                Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(defined))))
            }
            "file" | "directory" => {
                let off = e.span.lo;
                let fi = self.file.file_of(off);
                let path = self.file_path(fi);
                let v = if dname == "file" { path } else { path.rsplit_once('/').map_or(String::new(), |p| p.0.to_string()) };
                Ok(Operand::value(TypeId::UNTYPED_STRING, Some(ConstVal::Str(Rc::from(v.as_bytes())))))
            }
            "line" => {
                let line = self.line_of(e.span.lo);
                Ok(Operand::value(TypeId::UNTYPED_INT, Some(ConstVal::Int(BigInt::from_i128(line as i128)))))
            }
            "procedure" => {
                let name = self.cur_proc_name();
                Ok(Operand::value(TypeId::UNTYPED_STRING, Some(ConstVal::Str(Rc::from(name.as_bytes())))))
            }
            _ => err(at(e.span), Category::Unsupported, format!("'#{dname}' is not supported by Vili yet")),
        }
    }

    /// `#defined(x)`: whether `x` (an identifier or `pkg.name`) names a declaration.
    fn is_defined(&mut self, x: &Expr) -> bool {
        match x.kind {
            ExprKind::Ident(sym) => self.lookup(sym).is_some(),
            ExprKind::Selector { x: px, name } => {
                let ExprKind::Ident(ps) = self.ex(px).kind else { return false };
                match self.lookup(ps).map(|s| self.out.syms[s].kind.clone()) {
                    Some(SymKind::Package(p)) => self.pkg_scopes[p].contains_key(&name.sym),
                    // Intrinsics and builtins Vili knows are exactly the ones it supports.
                    Some(SymKind::Intrinsics) => super::intrinsics::is_known(self.nm(&name)),
                    _ => false,
                }
            }
            _ => false,
        }
    }
}
