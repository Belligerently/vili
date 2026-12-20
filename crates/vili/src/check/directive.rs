//! Compile-time directives (M4): `#assert`, `#panic`, `#config`, `#defined`, `#file`,
//! `#line`, `#procedure`, following the official compiler (dev-2026-12,
//! `check_builtin.cpp` `check_builtin_procedure_directive`, `check_expr.cpp`).

use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
    pub(super) fn directive_expr(&mut self, e: &Expr, name: &Name, args: &[ExprId], hint: Option<TypeId>) -> PResult<Operand> {
        let dname = self.nm(name).to_string();
        match dname.as_str() {
            "assert" => {
                if args.is_empty() || args.len() > 2 {
                    return err(at(e.span), Category::ArgCount, "'#assert' expects either 1 or 2 arguments");
                }
                let a0 = self.ex(args[0]);
                let o = self.expr(a0, None)?;
                let Some(ConstVal::Bool(ok)) = o.val.filter(|_| o.ty.is_boolean()) else {
                    // Reported at the directive, as upstream (M7.5).
                    return self.not_constant(a0, e.span, Category::InvalidOp, format!("'{}' is not a constant boolean", self.text(a0)));
                };
                if args.len() == 2 {
                    let a1 = self.ex(args[1]);
                    let m = self.expr(a1, None)?;
                    if !matches!(m.val, Some(ConstVal::Str(_))) {
                        return err(at(e.span), Category::InvalidOp, format!("'{}' is not a constant string", self.text(a1)));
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
                // `-define:NAME=value` (M5.5; upstream `check_config_define_value`): the text
                // is read as a value of the default's type.
                let ne = self.ex(*n);
                let name = self.text(ne);
                let Some(text) = self.prog.defines.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone()) else {
                    return Ok(o);
                };
                let t = o.ty;
                let bad = |what: &str| format!("-define:{name}={text} is not a valid '{}' for '#config', expected {what}", self.tname(t));
                let v = if t.core() == Core::Enum {
                    let Some(TypeKind::Enum(en)) = self.base_kind(t) else { unreachable!() };
                    match self.out.tt.names.lookup(&text).and_then(|s| en.fields.iter().find(|f| f.0 == s)) {
                        Some(f) => Operand::value(t, Some(ConstVal::Int(BigInt::from_i128(f.1)))),
                        None => {
                            return err(
                                at(ne.span),
                                Category::TypeMismatch,
                                format!("-define:{name}={text} does not name a field of '{}' for '#config'", self.tname(t)),
                            );
                        }
                    }
                } else if t.core() == Core::String || t == TypeId::UNTYPED_STRING || t.core() == Core::Cstring {
                    Operand::value(TypeId::UNTYPED_STRING, Some(ConstVal::Str(Rc::from(text.as_bytes()))))
                } else if t.is_boolean() {
                    match text.as_str() {
                        "true" | "false" => Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(text == "true"))),
                        _ => return err(at(ne.span), Category::TypeMismatch, bad("'true' or 'false'")),
                    }
                } else if t.is_numeric() {
                    // A leading sign, then a literal (M5.5: `-define:X=-0x7f`, upstream test
                    // `define_config`).
                    let (neg, digits) = match text.strip_prefix('-') {
                        Some(d) => (true, d),
                        None => (false, text.strip_prefix('+').unwrap_or(&text)),
                    };
                    let int = crate::lexer::parse_int(digits).ok().map(|i| if neg { i.neg() } else { i });
                    let float = if int.is_none() { Rat::from_decimal(digits).map(|r| if neg { r.neg() } else { r }) } else { None };
                    match (int, float) {
                        (Some(i), _) => Operand::value(TypeId::UNTYPED_INT, Some(ConstVal::Int(i))),
                        (None, Some(r)) if r.is_zero() => Operand::value(TypeId::UNTYPED_FLOAT, Some(ConstVal::Float(FVal::F64(0.0)))),
                        (None, Some(r)) => Operand::value(TypeId::UNTYPED_FLOAT, Some(ConstVal::Float(FVal::Exact(Box::new(r))))),
                        _ => return err(at(ne.span), Category::TypeMismatch, bad("a number literal")),
                    }
                } else {
                    return err(
                        at(ne.span),
                        Category::TypeMismatch,
                        format!("-define:{name} cannot set a '#config' of type '{}', only strings, booleans, numbers and enums can be set", self.tname(t)),
                    );
                };
                if t.is_untyped() || v.ty == t {
                    return Ok(v);
                }
                // A typed default: the value must be assignable (and representable).
                self.convert(ne, &v, t, "#config")?;
                let val = self.out.const_of(ne.id).cloned().or(v.val);
                Ok(Operand::value(t, val))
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
            "load" => Ok(self.load_directive(e, args, hint, true)?.expect("must exist")),
            "exists" => self.exists_directive(e, args),
            "load_directory" => self.load_directory_directive(e, args),
            "load_hash" => self.hash_directive(e, args, true),
            "hash" => self.hash_directive(e, args, false),
            "location" => self.location_directive(e, args),
            "procedure" => {
                let name = self.cur_proc_name();
                Ok(Operand::value(TypeId::UNTYPED_STRING, Some(ConstVal::Str(Rc::from(name.as_bytes())))))
            }
            _ => err(at(e.span), Category::Unsupported, format!("'#{dname}' is not supported by Vili yet")),
        }
    }

    /// `#location()` / `#location(entity)` (M7): a `runtime.Source_Code_Location` of the
    /// directive, or of the entity's declaration with its enclosing procedure (upstream
    /// `check_builtin.cpp` and `lb_build_builtin_proc`'s "location").
    pub(super) fn location_directive(&mut self, e: &Expr, args: &[ExprId]) -> PResult<Operand> {
        if args.len() > 1 {
            // Upstream reports the count and still checks the first argument, whose error
            // (at the same position) comes first.
            let a = self.ex(args[0]);
            if matches!(a.kind, ExprKind::Ident(_) | ExprKind::Selector { .. }) {
                self.expr(a, None)?;
            }
            return err(at(a.span), Category::ArgCount, format!("'#location' expects either 0 or 1 arguments, got {}", args.len()));
        }
        // The argument is checked first (its errors come before the runtime's absence).
        let mut target = None;
        if let Some(&a) = args.first() {
            let a = self.ex(a);
            let sym = match a.kind {
                ExprKind::Ident(_) | ExprKind::Selector { .. } => {
                    // Upstream checks the entity like an operand (`check_ident`/`check_selector`).
                    let o = self.expr(a, None)?;
                    if matches!(o.kind, OpKind::TypeExpr(_) | OpKind::RecordTemplate(_)) {
                        return err(at(a.span), Category::TypeMismatch, format!("'{}' is not an expression but a type", self.text(a)));
                    }
                    self.out.ident(a.id)
                }
                _ => None,
            };
            let Some(sym) = sym else {
                return err(at(a.span), Category::InvalidOp, "'#location' expected a valid entity name");
            };
            target = Some(self.out.syms[sym].span);
        }
        let mut loc = self.location_of(e.span)?;
        if let Some(span) = target {
            let fi = self.file.file_of(span.lo);
            let (line, column) = self.line_col_of(span.lo);
            loc.file_path = self.file_path(fi);
            loc.line = line as i32;
            loc.column = column as i32;
            loc.procedure = self.enclosing_proc_name(span.lo);
        }
        let ty = loc.ty;
        let k = self.out.key(e.id.0);
        self.out.locations.insert(k, loc);
        Ok(Operand::value(ty, None))
    }

    /// The name of the innermost procedure whose literal contains `off` ("" for none).
    fn enclosing_proc_name(&self, off: u32) -> String {
        let mut best: Option<(u32, String)> = None;
        for p in &self.out.procs {
            let span = match (p.decl, p.lit) {
                (_, Some(l)) => self.file.procs[l as usize].span,
                (Some(d), None) => match &self.file.decls[d] {
                    Decl::Proc { lit, .. } => lit.span,
                    _ => continue,
                },
                _ => continue,
            };
            if span.lo <= off && off < span.hi && best.as_ref().is_none_or(|(w, _)| span.hi - span.lo < *w) {
                best = Some((span.hi - span.lo, p.name.clone()));
            }
        }
        best.map(|b| b.1).unwrap_or_default()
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
