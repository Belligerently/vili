//! Procedure resolution and call checking: direct calls, procedure groups, built-in
//! procedures and conversions.

use super::args::CalleeView;
use super::poly::ArgInfo;
use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
    /// Fail if a call to a procedure with a `deferred_*` attribute was checked since `mark`
    /// (a length of `deferred_calls`) within `e`: such a call is not allowed where it may
    /// not be evaluated, since its deferred procedure runs at the end of the scope anyway
    /// (M7.5, upstream issues 5105 and 5569). `place` completes the message.
    /// An inlined call of a procedure that enables target features: the calling procedure
    /// must enable each of them (M7.5, upstream `check_call_expr`: LLVM does not inline a
    /// callee with a superset of the caller's features).
    fn inlined_features(&mut self, e: &Expr, pid: usize, site: Option<bool>) -> PResult<()> {
        let p = &self.out.procs[pid];
        if !site.unwrap_or(p.force_inline) {
            return Ok(());
        }
        let Some(features) = p.features.clone().filter(|f| !f.is_empty()) else { return Ok(()) };
        let Some(cur) = self.cur_proc else {
            return err(at(e.span), Category::InvalidOp, "Calling a '#force_inline' procedure that enables target features is not allowed at file scope");
        };
        let scope = self.out.procs[cur].features.clone().unwrap_or_default();
        if let Some(missing) = features.split(',').find(|f| !scope.split(',').any(|s| s == *f)) {
            return err(
                at(e.span),
                Category::InvalidOp,
                format!("Inlined procedure enables target feature '{missing}', this requires the calling procedure to at least enable the same feature"),
            );
        }
        Ok(())
    }

    pub(super) fn no_deferred_call(&self, mark: usize, e: &Expr, place: &str) -> PResult<()> {
        if self.deferred_calls[mark..].iter().any(|&p| e.span.lo <= p && p < e.span.hi) {
            return err(at(e.span), Category::InvalidOp, format!("Procedure calls that have an associated deferred procedure are not allowed {place}"));
        }
        Ok(())
    }

    pub(super) fn call(&mut self, e: &Expr, callee: &Expr, args: &'a [ExprId], hint: Option<TypeId>) -> PResult<Operand> {
        let site_inline = self.inline_call.take();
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
                return self.builtin_call(e, b, callee, args, hint);
            }
            OpKind::RecordTemplate(i) => {
                let t = self.instantiate_record(i, args, callee.span)?;
                return Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false });
            }
            OpKind::ProcRef => {}
            OpKind::Value if matches!(self.base_kind(cop.ty), Some(TypeKind::Proc(_))) => {}
            _ => return err(at(callee.span), Category::InvalidOp, format!("'{}' is not a procedure", self.text(callee))),
        }
        let direct = self.out.ident(strip_parens(self.file, callee).id).and_then(|s| match &self.out.syms[s].kind {
            SymKind::Proc(pid) => Some(Ok(*pid)),
            SymKind::ProcGroup(pids) => Some(Err(pids.clone())),
            _ => None,
        });
        let mut pid = match direct {
            Some(Ok(pid)) => pid,
            Some(Err(pids)) => self.resolve_group(callee, &pids, args)?,
            None => return self.indirect_call(e, callee, cop.ty, args),
        };
        if self.out.procs[pid].deferred.is_some() {
            self.deferred_calls.push(e.span.lo);
        }
        self.inlined_features(e, pid, site_inline)?;
        // `@(disabled=true)`: the call is checked but dropped, its arguments unevaluated,
        // and the procedure is not reached through it; a polymorphic one is not
        // instantiated (upstream `check_entity_decl`/`lb_build_call_expr`; M5.5).
        if self.out.procs[pid].disabled {
            if self.out.procs[pid].poly {
                self.infer(pid, args, true)?;
            } else {
                let cv = self.callee_view(pid);
                self.check_args(e, callee, &cv, args)?;
            }
            self.out.set_call(e.id, CallTarget::Proc(pid));
            return Ok(Self::results_operand(&[]));
        }
        if self.out.procs[pid].poly {
            let b = self.infer(pid, args, true)?.expect("strict inference");
            pid = self.instantiate(pid, b, strip_parens(self.file, callee).span)?;
        }
        if self.out.procs[pid].cc == Cc::Odin {
            self.context_call(e)?;
        }
        self.reach_proc(pid);
        if let Some((_, d)) = self.out.procs[pid].deferred {
            self.reach_proc(d);
        }
        self.out.set_call(e.id, CallTarget::Proc(pid));
        let cv = self.callee_view(pid);
        self.check_args(e, callee, &cv, args)?;
        let results = self.out.procs[pid].results.clone();
        if results.len() == 2 && self.out.procs[pid].optional_second {
            // `#optional_ok`/`#optional_allocator_error`: a single value where one is
            // wanted; multi-value contexts take both (upstream `optional_ok_one`).
            self.out.optional_calls.insert(self.out.key(e.id.0));
            return Ok(Operand::value(results[0], None));
        }
        Ok(Self::results_operand(&results))
    }

    /// A call through a procedure value (M4).
    fn indirect_call(&mut self, e: &Expr, callee: &Expr, t: TypeId, args: &'a [ExprId]) -> PResult<Operand> {
        let Some(TypeKind::Proc(sig)) = self.base_kind(t) else { unreachable!() };
        let sig = sig.clone();
        let bt = self.out.tt.base(t).unwrap_or(t);
        let info = self.out.proc_types.get(&bt).cloned().unwrap_or_default();
        let n = sig.params.len();
        let cv = CalleeView {
            name: self.text(callee),
            params: sig.params.to_vec(),
            names: if info.names.len() == n { info.names.clone() } else { vec![String::new(); n] },
            defaults: if info.defaults.len() == n { info.defaults.clone() } else { vec![None; n] },
            variadic: info.variadic,
            c_vararg: sig.variadic,
            c_vararg_elem: None,
            consts: vec![false; n],
            any_int: vec![false; n],
            instance: None,
        };
        self.out.set_call(e.id, CallTarget::Indirect(bt));
        if sig.cc == crate::types::table::CallConv::Odin {
            self.context_call(e)?;
        }
        self.check_args(e, callee, &cv, args)?;
        Ok(Self::results_operand(&sig.results))
    }

    /// The operand of a call with these results.
    /// A call of an "odin" procedure: it needs a context, which global initializers do
    /// not have (upstream `check_call_arguments`).
    fn context_call(&mut self, e: &Expr) -> PResult<()> {
        if self.cur_proc.is_none() {
            return err(at(e.span), Category::InvalidOp, "Procedures requiring a 'context' cannot be called at the global scope");
        }
        self.need_context();
        Ok(())
    }

    pub(super) fn results_operand(results: &[TypeId]) -> Operand {
        match results.len() {
            0 => Operand { ty: TypeId::INVALID, val: None, kind: OpKind::NoValue, addr: false },
            1 => Operand::value(results[0], None),
            _ => Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Tuple(results.to_vec().into()), addr: false },
        }
    }

    /// Pick the member of a procedure group a call refers to (upstream
    /// `check_call_arguments_proc_group`, simplified): every argument must be assignable to
    /// the parameter; exact type matches score higher than conversions of untyped constants.
    fn resolve_group(&mut self, callee: &Expr, pids: &[usize], args: &'a [ExprId]) -> PResult<usize> {
        // M5: named arguments (`loc=loc`), `..spread` and variadic members, matched per
        // member as upstream `check_call_arguments_proc_group` does.
        let mut gargs: Vec<GroupArg> = Vec::new();
        for &a in args {
            let ae = self.ex(a);
            let (name, spread, x) = match ae.kind {
                ExprKind::FieldValue { field, value } => (Some(self.text(self.ex(field))), false, value),
                ExprKind::Spread(x) => (None, true, x),
                _ => (None, false, a),
            };
            let xe = self.ex(x);
            // An implicit selector has no type of its own: each member's parameter decides
            // whether it fits (upstream `arg_is_deferrable_untyped_expr`; M5.5:
            // `uuid.generate_v8_hash(ns, "", .SHA512)`). It is checked against the chosen
            // member's parameter with the call.
            // So does an untyped compound literal (M7, core:archive `extract_current(it, to,
            // {password = ..})`; upstream `arg_is_deferrable_untyped_expr`).
            // M7.5 (tests/core/compress): a ternary of those too, as upstream.
            if self.deferrable_untyped(xe) {
                gargs.push(GroupArg { name, spread, info: ArgInfo { ty: TypeId::INVALID, val: None, is_type: false, span: xe.span, expr: x } });
                continue;
            }
            let o = self.expr(xe, None)?;
            // A call with several results gives one argument per result (M7, upstream
            // `check_call_arguments_proc_group` unpacking; cbor `err_conv(decode(..))` and
            // `_encode_uint(e.writer, _int_to_uint(i))`).
            if let OpKind::Tuple(ts) = &o.kind
                && name.is_none()
                && !spread
            {
                for &t in ts.iter() {
                    gargs.push(GroupArg { name: None, spread: false, info: ArgInfo { ty: t, val: None, is_type: false, span: xe.span, expr: x } });
                }
                continue;
            }
            let is_type = matches!(o.kind, OpKind::TypeExpr(_));
            let ty = match o.kind {
                OpKind::TypeExpr(t) => t,
                _ => {
                    self.expect_value(xe, &o)?;
                    o.ty
                }
            };
            gargs.push(GroupArg { name, spread, info: ArgInfo { ty, val: o.val.clone(), is_type, span: xe.span, expr: x } });
        }
        let ops: Vec<&ArgInfo> = gargs.iter().map(|g| &g.info).collect();
        // Scores are scaled by 4 so that a variadic element can rank just below a direct match
        // (upstream `assign_score_function`).
        let mut best: Vec<(usize, u32)> = Vec::new();
        for &pid in pids {
            // A disabled member is never chosen (upstream `check_proc_group`).
            if self.out.procs[pid].disabled {
                continue;
            }
            if self.out.procs[pid].poly {
                // A template fits when inference succeeds and its other parameters accept
                // their arguments; polymorphic parameters rank below exact matches.
                if let Some(b) = self.infer(pid, args, false)? {
                    let score = self.poly_score;
                    if self.where_holds(pid, &b)? {
                        best.push((pid, score));
                    }
                }
                continue;
            }
            if let Some(score) = self.group_member_score(pid, &gargs) {
                best.push((pid, score));
            }
        }
        // M7 (ols `clone_type(^Ident)` with `^Expr` and `^Node` members): among members with
        // the same score, the one whose arguments convert through fewer `using` levels
        // (upstream scores a subtype conversion as distance `4 + level`).
        let levels = |s: &Self, pid: usize| -> u32 {
            let p = &s.out.procs[pid];
            if p.poly {
                return 0;
            }
            gargs
                .iter()
                .enumerate()
                .filter(|(_, g)| g.name.is_none() && !g.spread && !g.info.is_type)
                .filter_map(|(i, g)| p.params.get(i).map(|&pt| s.out.tt.subtype_level(g.info.ty, pt)))
                .sum()
        };
        let Some(max) = best.iter().map(|b| b.1).max() else {
            if let Some(d) = self.container_arg_mismatch(callee, pids, &gargs) {
                return Err(d);
            }
            let tys: Vec<String> =
                ops.iter().map(|o| if o.ty == TypeId::INVALID { self.text(self.ex(o.expr)).to_string() } else { self.tname(o.ty) }).collect();
            return err(
                at(callee.span),
                Category::TypeMismatch,
                format!("No procedures or ambiguous call for procedure group '{}' that match with the given arguments ({})", self.text(callee), tys.join(", ")),
            );
        };
        let mut top: Vec<usize> = best.iter().filter(|b| b.1 == max).map(|b| b.0).collect();
        if top.len() > 1 {
            let lv: Vec<u32> = top.iter().map(|&p| levels(self, p)).collect();
            let min = *lv.iter().min().unwrap();
            if lv.iter().filter(|&&l| l == min).count() == 1 {
                top = vec![top[lv.iter().position(|&l| l == min).unwrap()]];
            }
        }
        if top.len() > 1 {
            return err(
                at(callee.span),
                Category::TypeMismatch,
                format!("Ambiguous procedure group call '{}' that match with the given arguments", self.text(callee)),
            );
        }
        Ok(top[0])
    }

    /// Upstream's diagnosis of a container-first group call that matches no member
    /// (`append(&d, "x")`): when some member takes this kind of container first, the first
    /// later argument its element type does not accept is reported, at that argument
    /// (M7, found by `difftest m7fuzz --invalid`; `check_call_arguments_proc_group`).
    /// Upstream's other diagnosis, a container passed without `&`, is reproduced for the
    /// first argument only.
    fn container_arg_mismatch(&self, callee: &Expr, pids: &[usize], gargs: &[GroupArg]) -> Option<Diag> {
        // 1 dynamic array, 2 fixed-capacity dynamic array, 3 slice, 4 array.
        let kind = |k: Option<TypeKind>| match k? {
            TypeKind::DynArray(e) => Some((1, e)),
            TypeKind::FixedDynArray { elem, .. } => Some((2, elem)),
            TypeKind::Slice(e) => Some((3, e)),
            TypeKind::Array { elem, .. } => Some((4, elem)),
            _ => None,
        };
        let pos: Vec<&ArgInfo> = gargs.iter().filter(|g| g.name.is_none()).map(|g| &g.info).collect();
        if pos.len() < 2 || pos[0].ty == TypeId::INVALID || pos[0].is_type {
            return None;
        }
        let deref = |t: TypeId| match self.base_kind(t) {
            Some(TypeKind::Pointer(e) | TypeKind::MultiPointer(e)) => e,
            _ => t,
        };
        let (ck, elem) = kind(self.base_kind(deref(pos[0].ty)))?;
        // The container kind of a member's first parameter, and whether it is a pointer.
        let first_param_kind = |pid: usize| -> Option<(u8, bool)> {
            let p = &self.out.procs[pid];
            if !p.poly {
                let t = *p.params.first()?;
                let ptr = matches!(self.base_kind(t), Some(TypeKind::Pointer(_)));
                return kind(self.base_kind(deref(t))).map(|k| (k.0, ptr));
            }
            // A template's first parameter, from its type expression: `^$T/[dynamic]$E`.
            let mut e = self.ex(self.out.proc_lit(self.file, pid)?.params.first()?.ty?);
            let ptr = matches!(e.kind, ExprKind::PointerType(_));
            loop {
                e = match e.kind {
                    ExprKind::PointerType(x) | ExprKind::MultiPointerType(x) | ExprKind::PolyType { spec: Some(x), .. } => self.ex(x),
                    ExprKind::Paren(x) => self.ex(x),
                    _ => break,
                };
            }
            let k = match e.kind {
                ExprKind::DynArrayType(_) => 1,
                ExprKind::FixedDynArrayType { .. } => 2,
                ExprKind::SliceType(_) => 3,
                ExprKind::ArrayType { .. } => 4,
                _ => return None,
            };
            Some((k, ptr))
        };
        let matching: Vec<bool> = pids.iter().filter_map(|&pid| first_param_kind(pid).filter(|k| k.0 == ck).map(|k| k.1)).collect();
        if matching.is_empty() {
            return None;
        }
        let mismatch =
            |i: usize| Diag::new(at(pos[i].span), Category::TypeMismatch, format!("mismatched argument #{} in call to '{}'", i + 1, self.text(callee)));
        if let Some(i) = (1..pos.len()).find(|&i| pos[i].ty != TypeId::INVALID && self.scaled_score(pos[i], elem, false).is_none()) {
            return Some(mismatch(i));
        }
        // The container itself where a member wants a pointer to it.
        let by_value = !matches!(self.base_kind(pos[0].ty), Some(TypeKind::Pointer(_) | TypeKind::MultiPointer(_)));
        (by_value && matching.iter().any(|&ptr| ptr)).then(|| mismatch(0))
    }

    /// How well the arguments of a group call fit the non-polymorphic member `pid`, or `None`.
    fn group_member_score(&self, pid: usize, gargs: &[GroupArg]) -> Option<u32> {
        let p = &self.out.procs[pid];
        if p.c_vararg {
            return None;
        }
        let n = p.params.len();
        let elem = |t: TypeId| match self.base_kind(t) {
            Some(TypeKind::Slice(e)) => e,
            _ => t,
        };
        let mut filled = vec![false; n];
        let any_int = self.any_int_params(pid);
        // A plain argument's score, or an `#any_int` conversion's, the lowest (upstream
        // `MAXIMUM_TYPE_DISTANCE`; M5.5).
        let fit = |s: &Self, a: &ArgInfo, i: usize| -> Option<u32> {
            s.scaled_score(a, p.params[i], false)
                .or_else(|| (any_int[i] && s.any_int_fits(s.ex(a.expr), a.ty, a.val.as_ref(), a.is_type, p.params[i])).then_some(0))
        };
        let (mut pos, mut score, mut named_seen) = (0usize, 0u32, false);
        for g in gargs {
            if let Some(name) = &g.name {
                named_seen = true;
                let i = p.param_names.iter().position(|n| n == name)?;
                if filled[i] {
                    return None;
                }
                filled[i] = true;
                // A named variadic argument is the slice itself (M7, upstream).
                score += fit(self, &g.info, i)?;
                continue;
            }
            if named_seen || pos >= n {
                return None;
            }
            if Some(pos) == p.variadic {
                filled[pos] = true;
                if g.spread {
                    score += self.scaled_score(&g.info, p.params[pos], false)?;
                    pos += 1;
                } else {
                    score += self.scaled_score(&g.info, elem(p.params[pos]), true)?;
                }
                continue;
            }
            if g.spread {
                return None;
            }
            score += fit(self, &g.info, pos)?;
            filled[pos] = true;
            pos += 1;
        }
        (0..n).all(|i| filled[i] || p.defaults[i].is_some() || Some(i) == p.variadic).then_some(score)
    }

    /// The operand of `size_of`/`align_of`/`len`...: a type or a value.
    pub(super) fn type_or_value_pub(&mut self, a: &Expr) -> PResult<(TypeId, Operand)> {
        self.type_or_value(a)
    }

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

    fn builtin_call(&mut self, e: &Expr, b: Builtin, callee: &Expr, args: &'a [ExprId], hint: Option<TypeId>) -> PResult<Operand> {
        if let Builtin::Intr(i) = b {
            return self.intrinsic_call(e, i, callee, args);
        }
        if matches!(
            b,
            Builtin::RawData
                | Builtin::Min
                | Builtin::Max
                | Builtin::Abs
                | Builtin::Clamp
                | Builtin::TypeOf
                | Builtin::TypeidOf
                | Builtin::TypeInfoOf
                | Builtin::Component(_)
                | Builtin::Conj
        ) {
            return self.builtin_m4(e, b, callee, args);
        }
        if let Builtin::Complex | Builtin::Quaternion = b {
            return self.complex_builtin(e, b, callee, args, hint);
        }
        if b == Builtin::Swizzle {
            return self.swizzle_builtin(callee, args, hint);
        }
        if b == Builtin::ExpandValues {
            if args.len() != 1 {
                // Upstream reports the count at the closing parenthesis.
                let close = close_paren(e.span);
                let many = if args.is_empty() { "few" } else { "many" };
                return err(close, Category::ArgCount, format!("Too {many} arguments for '{}', expected 1, got {}", self.text(callee), args.len()));
            }
            let x = self.ex(args[0]);
            let o = self.expr(x, None)?;
            self.expect_value(x, &o)?;
            return self.expand_values(callee, &o);
        }
        if b == Builtin::SoaZip {
            return self.soa_zip_builtin(e, callee, args, hint);
        }
        if b == Builtin::SoaUnzip {
            return self.soa_unzip_builtin(e, callee, args);
        }
        let name = self.text(callee);
        let want = match b {
            Builtin::OffsetOf | Builtin::OffsetOfByString => 2,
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
        // Upstream: `len`/`cap` take the type hint when it is exactly `int` or `uint`.
        let int = match hint {
            Some(h) if matches!(b, Builtin::Len | Builtin::Cap) && (h == TypeId::int(IntTy::Int) || h == TypeId::int(IntTy::Uint)) => h,
            _ => TypeId::int(IntTy::Int),
        };
        let untyped = |v: u64| Operand::value(TypeId::UNTYPED_INT, Some(ConstVal::Int(BigInt::from_i128(v as i128))));
        match b {
            Builtin::SizeOf | Builtin::AlignOf => {
                let (t, _) = self.type_or_value(a0)?;
                let l = self.layout_of(t, a0.span)?;
                Ok(untyped(if b == Builtin::SizeOf { l.size } else { l.align }))
            }
            Builtin::OffsetOf | Builtin::OffsetOfByString => {
                // `offset_of(T, field)`, `offset_of(value.field)` or
                // `offset_of_by_string(T, "field")` (M7). A `uintptr` constant, as upstream
                // (Vili gave an untyped integer before M7).
                let (st, fname, span) = if b == Builtin::OffsetOfByString {
                    let t = self.resolve_type(a0)?;
                    let f = self.ex(args[1]);
                    let fo = self.expr(f, None)?;
                    let Some(ConstVal::Str(s)) = fo.val.as_ref().filter(|s| matches!(s, ConstVal::Str(x) if !x.is_empty())) else {
                        return err(at(f.span), Category::TypeMismatch, "Expected a constant (non-empty) string for field argument");
                    };
                    if matches!(t.core(), Core::Array) {
                        return err(at(f.span), Category::TypeMismatch, format!("Invalid a struct type for '{name}', got '{}'", self.tname(t)));
                    }
                    (t, String::from_utf8_lossy(s).into_owned(), a0.span)
                } else if args.len() == 2 {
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
                let off = match self.struct_field(st, &fname) {
                    Some((idx, _)) => {
                        self.layout_of(st, span)?;
                        let offs = self.out.tt.field_offsets(st).map_err(|_| Diag::new(at(span), Category::InvalidOp, "Type is not complete here"))?;
                        offs[idx as usize]
                    }
                    // A field promoted by `using` (M7: core:nbio's `_pool_link`, inside a
                    // `using _: struct #raw_union`), as upstream `lookup_field` finds it.
                    None => match self.using_field(st, &fname, span)? {
                        Some((super::aggr::UsingPath::Direct(off), _)) => off,
                        Some((super::aggr::UsingPath::Pointer { .. }, _)) => {
                            return err(at(span), Category::InvalidOp, format!("Field '{fname}' is embedded via a pointer in '{}'", self.tname(st)));
                        }
                        None => return err(at(span), Category::Undeclared, format!("'{}' has no field named '{fname}'", self.tname(st))),
                    },
                };
                Ok(Operand::value(TypeId::int(IntTy::Uintptr), Some(ConstVal::Int(BigInt::from_i128(off as i128)))))
            }
            Builtin::Len | Builtin::Cap => {
                let o = self.expr(a0, None)?;
                // `len([N]T)` / `len([Enum]T)` of an array type (upstream allows a type).
                if let OpKind::TypeExpr(t) = o.kind
                    && let Some(TypeKind::Array { len, .. } | TypeKind::EnumArray { len, .. }) = self.base_kind(t)
                {
                    return Ok(untyped(len));
                }
                // `cap([dynamic; N]T)` (M7): `N`.
                if let OpKind::TypeExpr(t) = o.kind
                    && b == Builtin::Cap
                    && let Some(TypeKind::FixedDynArray { cap, .. }) = self.base_kind(t)
                {
                    return Ok(untyped(cap));
                }
                // `len(E)`: the number of members; `cap(E)`: `max - min + 1` (upstream; M5.5).
                if let OpKind::TypeExpr(t) = o.kind
                    && let Some(TypeKind::Enum(en)) = self.base_kind(t)
                {
                    let vals = en.fields.iter().map(|f| f.1);
                    let n = if b == Builtin::Len {
                        en.fields.len() as u64
                    } else {
                        match (vals.clone().min(), vals.max()) {
                            (Some(lo), Some(hi)) => (hi - lo + 1) as u64,
                            _ => 0,
                        }
                    };
                    return Ok(untyped(n));
                }
                self.expect_value(a0, &o)?;
                if o.ty == TypeId::UNTYPED_STRING {
                    let Some(ConstVal::Str(s)) = &o.val else { unreachable!() };
                    let n = s.len() as u64;
                    self.set_final(a0, TypeId::STRING, o.val.clone());
                    if b == Builtin::Cap {
                        return err(at(callee.span), Category::InvalidOp, format!("Invalid argument for 'cap': '{}'", self.text(a0)));
                    }
                    return Ok(untyped(n));
                }
                // Upstream (check_builtin.cpp, BuiltinProc_len) looks through one pointer. A
                // constant result (a constant string, an array) is an untyped integer there.
                let t = match self.base_kind(o.ty) {
                    Some(TypeKind::Pointer(inner)) => inner,
                    _ => o.ty,
                };
                match self.base_kind(t) {
                    Some(TypeKind::Array { len, .. } | TypeKind::EnumArray { len, .. }) => Ok(untyped(len)),
                    Some(TypeKind::Slice(_)) | Some(TypeKind::DynArray(_)) | Some(TypeKind::Map { .. }) => Ok(Operand::value(int, None)),
                    // `[dynamic; N]T` (M7): `cap` is the constant `N`, `len` a value.
                    Some(TypeKind::FixedDynArray { cap, .. }) if b == Builtin::Cap => Ok(untyped(cap)),
                    Some(TypeKind::FixedDynArray { .. }) => Ok(Operand::value(int, None)),
                    // `#soa` arrays (M7, upstream): `N` of `#soa[N]T`; `len` of a slice; `len`
                    // and `cap` of a dynamic array.
                    Some(TypeKind::Struct(crate::types::StructType { soa: Some(s), .. })) => match s.kind {
                        crate::types::SoaKind::Fixed => Ok(untyped(s.count)),
                        // `#soa[dynamic; N]T` (M7.5): `cap` is `N`.
                        crate::types::SoaKind::FixedDynamic if b == Builtin::Cap => Ok(untyped(s.count)),
                        crate::types::SoaKind::Slice if b == Builtin::Cap => {
                            err(at(e.span), Category::InvalidOp, format!("Invalid argument for '{name}': '{}' of type '{}'", self.text(a0), self.tname(o.ty)))
                        }
                        _ => Ok(Operand::value(int, None)),
                    },
                    _ if matches!(t.core(), Core::String | Core::String16) && b == Builtin::Len => {
                        if let Some(ConstVal::Str(s)) = &o.val {
                            // A `string16` constant's length is in UTF-16 units (M7).
                            let n = if t.core() == Core::String16 { crate::types::utf16_units(s).len() } else { s.len() };
                            return Ok(untyped(n as u64));
                        }
                        Ok(Operand::value(int, None))
                    }
                    // `runtime.cstring_len` (upstream `lb_build_builtin_proc`), M5.
                    _ if matches!(t.core(), Core::Cstring | Core::Cstring16) && b == Builtin::Len => {
                        if self.prog.runtime.is_none() {
                            return err(at(a0.span), Category::Unsupported, "'len' of a cstring needs the runtime ('--runtime')");
                        }
                        self.runtime_proc(if t.core() == Core::Cstring { "cstring_len" } else { "cstring16_len" }, a0.span)?;
                        Ok(Operand::value(int, None))
                    }
                    _ => err(at(e.span), Category::InvalidOp, format!("Invalid argument for '{name}': '{}' of type '{}'", self.text(a0), self.tname(o.ty))),
                }
            }
            Builtin::RawData
            | Builtin::Min
            | Builtin::Max
            | Builtin::Abs
            | Builtin::Clamp
            | Builtin::TypeOf
            | Builtin::TypeidOf
            | Builtin::TypeInfoOf
            | Builtin::Component(_)
            | Builtin::Conj
            | Builtin::Swizzle
            | Builtin::ExpandValues
            | Builtin::Complex
            | Builtin::Quaternion
            | Builtin::SoaZip
            | Builtin::SoaUnzip
            | Builtin::Intr(_) => unreachable!(),
            Builtin::Card => {
                let o = self.expr(a0, None)?;
                self.expect_value(a0, &o)?;
                if o.ty.core() != Core::BitSet {
                    return err(at(a0.span), Category::InvalidOp, format!("Expected a bit_set for 'card', got '{}'", self.tname(o.ty)));
                }
                if let Some(ConstVal::Int(v)) = &o.val {
                    let n = v.count_ones();
                    return Ok(Operand::value(int, Some(ConstVal::Int(BigInt::from_i128(n as i128)))));
                }
                let _ = e;
                Ok(Operand::value(int, None))
            }
        }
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

/// An argument of a procedure-group call (M5).
struct GroupArg {
    name: Option<String>,
    spread: bool,
    info: ArgInfo,
}
