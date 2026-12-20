//! Polymorphic record types (M5): `Maybe :: union($T: typeid) {T}`,
//! `Pair :: struct($K, $V: typeid) {...}`, `Buf :: struct($N: int) {...}`.
//!
//! Following the official compiler (`check_struct_type`/`check_union_type` with
//! polymorphic parameters, `check_polymorphic_record_type`), a declaration with record
//! parameters is a *template*. `Name(args)` creates (once per argument list) a named type
//! whose base is the template's literal resolved with the parameters bound. Each instance
//! has its own identity, `Type_Info` and typeid; its canonical name is the template's
//! followed by the bindings (upstream `write_canonical_entity_name`:
//! `runtime::Maybe(T:$int)`), and its printed name is `Maybe(int)`.

use super::poly::{Binding, Bindings};
use super::*;

/// A polymorphic record declaration.
#[derive(Clone, Debug)]
pub struct RecordTemplate {
    pub name: String,
    /// Canonical entity name of the declaration (`pkg::Name`).
    pub canon: String,
    /// The struct or union literal (index into `File::type_lits`).
    pub lit: u32,
    /// The declaring file (its scope resolves the body).
    pub file: usize,
    /// Offset of the declaration's name.
    pub lo: u32,
    /// The record literal's span (upstream reports record errors at its keyword).
    pub span: Span,
}

/// One instantiation argument, checked in the caller's context.
enum RecordArg {
    Type(TypeId),
    Value(Operand, ExprId),
}

impl<'a> Checker<'a> {
    fn record_params(&self, ti: usize) -> &'a [Param] {
        let f: &'a File = self.file;
        match &f.type_lits[self.record_templates[ti].lit as usize] {
            TypeLit::Struct { params, .. } | TypeLit::Union { params, .. } => params,
            _ => unreachable!("record templates are structs or unions"),
        }
    }

    /// Is `param` a type parameter (`$T: typeid`, `$T: typeid/Spec`)? Returns its
    /// specialization pattern.
    fn record_type_param(&self, p: &Param) -> Option<Option<ExprId>> {
        let t = p.ty?;
        match strip_parens(self.file, self.ex(t)).kind {
            ExprKind::TypeidType(spec) => Some(spec),
            _ => None,
        }
    }

    /// `Name(args)` for template `ti`: the instance type.
    pub(super) fn instantiate_record(&mut self, ti: usize, args: &'a [ExprId], span: Span) -> PResult<TypeId> {
        let params = self.record_params(ti);
        // Arguments by parameter: positional first, then `name = value`.
        let mut by_param: Vec<Option<ExprId>> = vec![None; params.len()];
        let mut pos = 0;
        for &a in args {
            let ae = self.ex(a);
            if let ExprKind::FieldValue { field, value } = ae.kind {
                let fname = self.text(self.ex(field));
                let Some(i) = params.iter().position(|p| self.nm(&p.name) == fname) else {
                    return err(at(self.ex(field).span), Category::Undeclared, format!("No parameter named '{fname}' for this polymorphic type"));
                };
                if by_param[i].is_some() {
                    return err(at(ae.span), Category::ArgCount, format!("Duplicate parameter '{fname}'"));
                }
                by_param[i] = Some(value);
                continue;
            }
            if pos >= params.len() {
                return err(at(ae.span), Category::ArgCount, format!("Too many polymorphic type arguments, expected {}", params.len()));
            }
            by_param[pos] = Some(a);
            pos += 1;
        }
        // Check the arguments here, in the caller's scope.
        let mut checked: Vec<Option<RecordArg>> = Vec::with_capacity(params.len());
        for (i, p) in params.iter().enumerate() {
            let Some(a) = by_param[i] else {
                checked.push(None);
                continue;
            };
            let ae = self.ex(a);
            if self.record_type_param(p).is_some() {
                checked.push(Some(RecordArg::Type(self.resolve_type(ae)?)));
            } else {
                // `.Green` for `$C: Col` (M5): the parameter's type, resolved in the
                // template's file, is the hint.
                let hint = match (strip_parens(self.file, ae).kind, p.ty) {
                    (ExprKind::ImplicitSel(_) | ExprKind::Compound { ty: None, .. }, Some(pt)) => {
                        let tmpl_file = self.record_templates[ti].file;
                        let prev = self.enter_file(tmpl_file);
                        let saved = self.scopes.split_off(1);
                        let r = self.resolve_type(self.ex(pt)).ok();
                        self.scopes.truncate(1);
                        self.scopes.extend(saved);
                        self.leave(prev);
                        r
                    }
                    _ => None,
                };
                let op = self.expr(ae, hint)?;
                if let OpKind::TypeExpr(t) = op.kind {
                    checked.push(Some(RecordArg::Type(t)));
                } else {
                    checked.push(Some(RecordArg::Value(op, a)));
                }
            }
        }
        // Bind them, and resolve the body, in the declaration's scope.
        let tmpl = self.record_templates[ti].clone();
        let prev = self.enter_file(tmpl.file);
        let saved = self.scopes.split_off(1);
        let saved_proc = self.cur_proc.take();
        let saved_lo = std::mem::take(&mut self.scope_lo);
        self.scopes.push(Scope::default());
        let r = self.record_instance(ti, &tmpl, params, checked, span);
        self.scopes.truncate(1);
        self.scopes.extend(saved);
        self.cur_proc = saved_proc;
        self.scope_lo = saved_lo;
        self.leave(prev);
        r
    }

    fn record_instance(&mut self, ti: usize, tmpl: &RecordTemplate, params: &'a [Param], checked: Vec<Option<RecordArg>>, span: Span) -> PResult<TypeId> {
        let mut b: Bindings = Vec::new();
        for (p, arg) in params.iter().zip(checked) {
            let binding = match (self.record_type_param(p), arg) {
                (Some(spec), Some(RecordArg::Type(t))) => {
                    self.bind_record(&mut b, p.name.sym, Binding::Type(t));
                    if let Some(spec) = spec
                        && !self.poly_match(self.ex(spec), t, &mut b)?
                    {
                        return err(
                            at(span),
                            Category::TypeMismatch,
                            format!("Cannot determine polymorphic type from parameter: '{}' to '{}'", self.tname(t), self.text(self.ex(spec))),
                        );
                    }
                    continue;
                }
                (Some(_), Some(RecordArg::Value(_, a))) => {
                    return err(at(self.ex(a).span), Category::TypeMismatch, format!("Expected a type for the polymorphic parameter '{}'", self.nm(&p.name)));
                }
                (None, Some(RecordArg::Type(t))) => {
                    return err(
                        at(span),
                        Category::TypeMismatch,
                        format!("Expected a constant value for '{}', got the type '{}'", self.nm(&p.name), self.tname(t)),
                    );
                }
                (None, Some(RecordArg::Value(op, a))) => {
                    let pt = match p.ty {
                        Some(t) => self.resolve_type(self.ex(t))?,
                        None => op.ty.default_type(),
                    };
                    let Some(v) = op.val.clone() else {
                        return err(
                            at(self.ex(a).span),
                            Category::InvalidOp,
                            format!("Expected a constant value for the polymorphic parameter '{}'", self.nm(&p.name)),
                        );
                    };
                    // A typed constant (`.Green` as `Col`) is assigned, an untyped one
                    // represented in the parameter type.
                    let v = if !op.ty.is_untyped() && (op.ty == pt || self.implicitly(op.ty, pt)) {
                        v
                    } else {
                        let r = self.represent(self.ex(a), &v, op.ty, pt, false)?;
                        // Upstream binds an untyped float as its exact value (`$F=1.0/10`
                        // for `0.1`), after checking that it is representable.
                        if matches!(v, ConstVal::Float(crate::types::FVal::Exact(_))) && matches!(r, ConstVal::Float(_)) { v } else { r }
                    };
                    Binding::Const(pt, v)
                }
                (spec, None) => {
                    let Some(d) = p.default else {
                        return err(at(span), Category::ArgCount, format!("Missing polymorphic parameter '{}'", self.nm(&p.name)));
                    };
                    let de = self.ex(d);
                    if spec.is_some() {
                        Binding::Type(self.resolve_type(de)?)
                    } else {
                        let op = self.expr(de, None)?;
                        let pt = match p.ty {
                            Some(t) => self.resolve_type(self.ex(t))?,
                            None => op.ty.default_type(),
                        };
                        let Some(v) = op.val.clone() else {
                            return err(at(de.span), Category::InvalidOp, "Expected a constant default value");
                        };
                        // As an argument: a typed default (`Direction.Both`, M5.5:
                        // `core:sync/chan`) is assigned, an untyped one represented.
                        let v = if !op.ty.is_untyped() && (op.ty == pt || self.implicitly(op.ty, pt)) { v } else { self.represent(de, &v, op.ty, pt, false)? };
                        Binding::Const(pt, v)
                    }
                }
            };
            self.bind_record(&mut b, p.name.sym, binding);
        }
        let key = (ti, format!("{b:?}"));
        self.check_instance_key(true, &key, &b);
        if let Some(&t) = self.record_instances.get(&key) {
            return Ok(t);
        }
        // A record whose body names a new instance of itself (`next: ^S([1]T)`) nests forever:
        // upstream's limit and diagnostic (M5.5, audit A-03: Vili overflowed its stack).
        if self.record_depth >= super::poly::MAX_INSTANTIATION_DEPTH {
            return Err(super::poly::too_deep(at(span), &tmpl.name));
        }
        // Names: `Maybe($T=int)` printed (upstream `write_type_to_string` of the instance's
        // parameter tuple), `runtime::Maybe(T:$int)` canonical.
        let mut display = format!("{}(", tmpl.name);
        let mut canon = format!("{}(", tmpl.canon);
        for (i, (n, binding)) in b.iter().enumerate() {
            if i > 0 {
                display.push_str(", ");
                canon.push(',');
            }
            canon.push_str(self.sym_str(*n));
            canon.push(':');
            display.push('$');
            display.push_str(self.sym_str(*n));
            display.push('=');
            match binding {
                Binding::Type(t) => {
                    display.push_str(&self.tname(*t));
                    canon.push('$');
                    canon.push_str(&self.out.tt.canonical(*t));
                }
                // Records do not bind constant aggregates (their arguments are refused).
                Binding::Agg(..) => unreachable!("a record instance with an aggregate binding"),
                Binding::Const(_, v) => {
                    display.push_str(&exact_value_string(self, v, 36));
                    let s = exact_value_string(self, v, 1 << 16);
                    canon.push_str("$$");
                    canon.push_str(&s.replace('@', "\\x40"));
                }
            }
        }
        display.push(')');
        canon.push(')');
        let core = match &self.file.type_lits[tmpl.lit as usize] {
            TypeLit::Struct { .. } => Core::Struct,
            _ => Core::Union,
        };
        let named = self.out.tt.declare_named(&display, core, false);
        // Registered before the body, so the body may refer to its own instance (`^Node(T)`).
        self.record_instances.insert(key, named);
        self.record_instance_of.insert(named, (ti, b));
        self.out.tt.canon.insert(named, canon.into());
        self.record_body = true;
        self.record_depth += 1;
        let r = self.type_lit(tmpl.lit, Some(named), tmpl.span);
        self.record_depth -= 1;
        self.record_body = false;
        let base = r?;
        self.out.tt.set_base(named, base);
        let pkg = self.nm(&self.file.packages.get(self.cur_pkg).map_or(self.file.package, |p| p.name)).into();
        self.out.named_decls.insert(named, super::typeinfo::NamedDecl { pkg, lo: tmpl.lo, procedure: "".into() });
        self.named_types.push((named, Span::new(tmpl.lo as usize, tmpl.lo as usize)));
        Ok(named)
    }

    fn bind_record(&mut self, b: &mut Bindings, name: Sym, binding: Binding) {
        let kind = binding.sym_kind();
        let s = self.add_sym(Some(name), Span::new(0, 0), kind);
        self.scopes.last_mut().unwrap().insert(name, s);
        b.push((name, binding));
    }

    /// The template and bindings of a record instance (through named aliases).
    pub(super) fn record_instance_info(&self, t: TypeId) -> Option<&(usize, Bindings)> {
        self.record_instance_of.get(&t)
    }
}

/// Upstream `exact_value_to_string` for the constants a record parameter can hold:
/// strings quoted (and, for a printed name, shortened past `limit` as upstream does),
/// floats as their exact rational (`3.0/2`), enums and runes as integers.
fn exact_value_string(c: &Checker, v: &ConstVal, limit: usize) -> String {
    use crate::types::FVal;
    match v {
        ConstVal::Int(i) => i.to_decimal(),
        ConstVal::Bool(b) => b.to_string(),
        ConstVal::Float(FVal::Exact(r)) => r.exact_string(),
        ConstVal::Float(FVal::F64(f)) => match crate::bignum::Rat::from_f64(*f) {
            Some(r) if !(*f == 0.0 && f.is_sign_negative()) => r.exact_string(),
            _ => format!("{f}"),
        },
        ConstVal::Str(s) => {
            let mut q = String::new();
            crate::types::canon::quote_to_ascii(&String::from_utf8_lossy(s), &mut q);
            let limit = limit.max(36);
            if q.len() <= limit {
                q
            } else {
                let n = limit / 5;
                format!("{}\"..{} chars..\"{}", &q[..n], q.len() - 2 * n, &q[q.len() - n..])
            }
        }
        ConstVal::Typeid(t) => c.out.tt.canonical(*t),
    }
}
