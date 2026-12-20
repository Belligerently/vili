//! Call lowering: direct and indirect calls, argument passing per the checked ABI,
//! default and caller-location arguments, results (moved from `lower.rs`, M4).

use super::*;

impl<'a> Lower<'a> {
    /// A call's results (empty for none).
    pub(super) fn call_expr(&mut self, e: &'a Expr) -> Vec<(V, TypeId)> {
        let ExprKind::Call { callee, .. } = e.kind else { unreachable!() };
        if let Some(CallTarget::Builtin(Builtin::Intr(i))) = self.ck.call(e.id) {
            return self.intrinsic(i, e);
        }
        if let Some(CallTarget::Builtin(Builtin::SoaUnzip)) = self.ck.call(e.id) {
            return self.soa_unzip(e);
        }
        if let Some(CallTarget::Builtin(Builtin::ExpandValues)) = self.ck.call(e.id) {
            let ExprKind::Call { args, .. } = e.kind else { unreachable!() };
            return self.expand_values(self.ex(self.ls(args)[0]));
        }
        // A call to a disabled procedure: nothing, its arguments included (M5.5).
        if let Some(CallTarget::Proc(pid)) = self.ck.call(e.id)
            && self.ck.procs[pid].disabled
        {
            return Vec::new();
        }
        let srcs = self.ck.call_args.get(&self.ck.key(e.id.0)).cloned().expect("checked call arguments");
        match self.ck.call(e.id) {
            Some(CallTarget::Proc(pid)) => self.call(CallKind::Direct(pid), &srcs),
            Some(CallTarget::Builtin(Builtin::Intr(i))) => self.intrinsic(i, e),
            Some(CallTarget::Indirect(pt)) => {
                let callee = self.ex(callee);
                let f = self.val(callee);
                let kept = self.keep(&[(f, pt)])[0];
                let (sig, _) = self.indirect_sig(pt);
                self.call(CallKind::Indirect(kept, sig), &srcs)
            }
            _ => unreachable!(),
        }
    }

    /// The address of procedure `pid` (a procedure value).
    pub(super) fn proc_addr(&mut self, pid: usize) -> ValueId {
        match self.callees[pid] {
            Callee::Func(f) => self.b.ins(InstKind::FuncAddr(f), Ty::Ptr),
            Callee::Extern(x) => self.b.ins(InstKind::ExternAddr(x), Ty::Ptr),
        }
    }

    /// The OIR signature of calls through values of procedure type `pt`.
    pub(super) fn indirect_sig(&mut self, pt: TypeId) -> (oir::SigId, abi::Lowered) {
        if let Some(s) = self.helpers.sigs.get(&pt) {
            return s.clone();
        }
        let Some(TypeKind::Proc(ps)) = self.base_kind(pt) else { unreachable!() };
        let ps = ps.clone();
        use crate::types::table::CallConv as TC;
        let mode = if ps.cc == TC::C { abi::Mode::C } else { abi::Mode::Odin };
        let lw = abi::lower_sig_ctx(self.tt, &ps.params, &ps.results, mode, ps.cc == TC::Odin);
        self.m.sigs.push(lw.sig.clone());
        let id = oir::SigId(self.m.sigs.len() as u32 - 1);
        self.helpers.sigs.insert(pt, (id, lw.clone()));
        (id, lw)
    }

    /// The values of a call's arguments, in parameter order (then the C variadic
    /// arguments). `#caller_location` and Odin variadic arguments are built first, in
    /// temporaries; the other arguments are then evaluated in order.
    pub(super) fn arg_values(&mut self, params: &[TypeId], srcs: &[ArgSrc]) -> (Vec<V>, Vec<TypeId>) {
        let mut pre: Vec<Option<Kept>> = vec![None; srcs.len()];
        // Calls with several results passed as several arguments (M5): evaluated once,
        // before the other arguments, their results kept.
        let mut tuples: FxHashMap<ExprId, Vec<(Kept, TypeId)>> = FxHashMap::default();
        for a in srcs.iter().flat_map(|a| match a {
            ArgSrc::Variadic(list) => list.iter().collect::<Vec<_>>(),
            a => vec![a],
        }) {
            if let ArgSrc::Tuple { call, .. } = *a
                && !tuples.contains_key(&call)
            {
                let vs = self.multi(self.ex(call));
                let kept = self.keep(&vs);
                tuples.insert(call, kept.into_iter().zip(vs.iter().map(|&(_, t)| t)).collect());
            }
        }
        for (i, a) in srcs.iter().enumerate() {
            match a {
                ArgSrc::Tuple { call, index } => {
                    let (k, t) = tuples[call][*index as usize];
                    let v = self.restore(k);
                    let v = self.coerce(v, t, params[i]);
                    pre[i] = Some(self.keep(&[(v, params[i])])[0]);
                }
                ArgSrc::Location(loc) => pre[i] = Some(Kept::Mem(self.location_value(loc))),
                // In the instance's context (M5.5 hardening).
                ArgSrc::InstDefault { expr, inst } => {
                    let saved = self.ck.inst.replace(*inst);
                    let v = self.val_as(self.ex(*expr), params[i]);
                    self.ck.inst.set(saved);
                    pre[i] = Some(self.keep(&[(v, params[i])])[0]);
                }
                ArgSrc::CallerExpr(text) => {
                    let d = self.str_data(text.as_bytes());
                    let n = self.iconst(Ty::I64, text.len() as u64);
                    let V::M(p) = self.make_string(d, n) else { unreachable!() };
                    let s = self.temp(TypeId::STRING);
                    let sp = self.slot_addr(s);
                    self.copy(sp, p, 16);
                    pre[i] = Some(Kept::Mem(s));
                }
                ArgSrc::Variadic(list) => {
                    let st = params[i];
                    let Some(TypeKind::Slice(elem)) = self.base_kind(st) else { unreachable!() };
                    let n = list.len() as u64;
                    let arr = self.tt.array(n, elem);
                    let asl = self.temp(arr);
                    let esize = self.size(elem) as u64;
                    let ealign = self.tt.align_of(elem).unwrap_or(1).max(1);
                    let stride = esize.div_ceil(ealign) * ealign;
                    let mut kept = Vec::new();
                    for x in list {
                        let v = match *x {
                            ArgSrc::Tuple { call, index } => {
                                let (k, t) = tuples[&call][index as usize];
                                let v = self.restore(k);
                                self.coerce(v, t, elem)
                            }
                            ArgSrc::Expr(x) => {
                                let x = self.ex(x);
                                self.val_as(x, elem)
                            }
                            _ => unreachable!("variadic argument source"),
                        };
                        kept.push(self.keep(&[(v, elem)])[0]);
                    }
                    for (k, kv) in kept.into_iter().enumerate() {
                        let v = self.restore(kv);
                        let base = self.slot_addr(asl);
                        let p = self.ptr_add(base, (k as u64 * stride) as u32);
                        self.store_mem(p, elem, v);
                    }
                    let s = self.temp(st);
                    let sp = self.slot_addr(s);
                    let data = if n == 0 { self.iconst(Ty::Ptr, 0) } else { self.slot_addr(asl) };
                    self.store_at(Ty::Ptr, sp, 0, data);
                    let len = self.iconst(Ty::I64, n);
                    self.store_at(Ty::I64, sp, 8, len);
                    pre[i] = Some(Kept::Mem(s));
                }
                _ => {}
            }
        }
        let mut es = Vec::new();
        let mut tys = Vec::new();
        for (i, a) in srcs.iter().enumerate() {
            if let ArgSrc::Expr(x) | ArgSrc::Default(x) | ArgSrc::CVararg(x) = a {
                let x = self.ex(*x);
                es.push(x);
                tys.push(params.get(i).copied().unwrap_or_else(|| self.ty(x)));
            }
        }
        let mut vals = self.vals_list(&es, Some(&tys)).into_iter();
        let mut out = Vec::with_capacity(srcs.len());
        let mut out_tys = Vec::with_capacity(srcs.len());
        let mut k = 0;
        for (i, a) in srcs.iter().enumerate() {
            match pre[i] {
                Some(kept) => {
                    out.push(self.restore(kept));
                    out_tys.push(params[i]);
                }
                None => {
                    let _ = a;
                    out.push(vals.next().unwrap());
                    out_tys.push(tys[k]);
                    k += 1;
                }
            }
        }
        (out, out_tys)
    }

    /// A `runtime.Source_Code_Location` in a fresh temporary.
    pub(super) fn location_value(&mut self, loc: &crate::check::Location) -> SlotId {
        let s = self.temp(loc.ty);
        let offs = self.tt.field_offsets(loc.ty).expect("checked layout");
        let p = self.slot_addr(s);
        for (fi, text) in [(0usize, loc.file_path.as_bytes()), (3, loc.procedure.as_bytes())] {
            let d = self.str_data(text);
            let a = self.ptr_add(p, offs[fi] as u32);
            self.store_at(Ty::Ptr, a, 0, d);
            let n = self.iconst(Ty::I64, text.len() as u64);
            self.store_at(Ty::I64, a, 8, n);
        }
        let line = self.iconst(Ty::I32, loc.line as u32 as u64);
        self.store_at(Ty::I32, p, offs[1] as u32, line);
        let col = self.iconst(Ty::I32, loc.column as u32 as u64);
        self.store_at(Ty::I32, p, offs[2] as u32, col);
        s
    }

    pub(super) fn call(&mut self, kind: CallKind, srcs: &[ArgSrc]) -> Vec<(V, TypeId)> {
        // A direct callee's signature is borrowed from the checker's tables (no per-call copy).
        let ck = self.ck;
        let owned;
        let params: &[TypeId] = match &kind {
            CallKind::Direct(pid) => &ck.procs[*pid].params,
            CallKind::Indirect(_, sig) => {
                let pt = self.helpers.sigs.iter().find(|(_, v)| v.0 == *sig).map(|(k, _)| *k).unwrap();
                let Some(TypeKind::Proc(ps)) = self.base_kind(pt) else { unreachable!() };
                owned = ps.params.to_vec();
                &owned
            }
        };
        let (evaluated, tys) = self.arg_values(params, srcs);
        if let CallKind::Direct(pid) = &kind
            && let Some(op) = ck.procs[*pid].target_op
        {
            let rt = ck.procs[*pid].results[0];
            return vec![(self.target_op(op, &evaluated, &tys, rt), rt)];
        }
        let deferred = match &kind {
            CallKind::Direct(pid) => ck.procs[*pid].deferred,
            CallKind::Indirect(..) => None,
        };
        let Some((dk, dpid)) = deferred else {
            return self.call_with(kind, evaluated, tys);
        };
        // `@(deferred_*=P)` (M5, upstream `lb_add_defer_proc`): `P` runs when the
        // enclosing scope closes, with the arguments and/or results of this call.
        let mut kept = Vec::new();
        if matches!(dk, DeferKind::In | DeferKind::InOut) {
            for (&v, &t) in evaluated.iter().zip(&tys) {
                kept.push(self.capture(v, t));
            }
        }
        let results = self.call_with(kind, evaluated, tys);
        if matches!(dk, DeferKind::Out | DeferKind::InOut) {
            for &(v, t) in &results {
                kept.push(self.capture(v, t));
            }
        }
        if let Some(scope) = self.defers.last_mut() {
            scope.push(Deferred::Call(dpid, kept, self.ctx));
        }
        results
    }

    /// A copy of `v` in a fresh temporary (read back when a deferred call runs).
    fn capture(&mut self, v: V, t: TypeId) -> (SlotId, TypeId) {
        let s = self.temp(t);
        let p = self.slot_addr(s);
        self.store_mem(p, t, v);
        (s, t)
    }

    /// A call with its argument values already evaluated (parameter order, then C
    /// variadic arguments).
    pub(super) fn call_with(&mut self, kind: CallKind, evaluated: Vec<V>, tys: Vec<TypeId>) -> Vec<(V, TypeId)> {
        let ck = self.ck;
        let owned;
        let (params, results, diverging, cc, lw): (&[TypeId], &[TypeId], bool, Cc, &abi::Lowered) = match &kind {
            CallKind::Direct(pid) => {
                let p = &ck.procs[*pid];
                (&p.params, &p.results, p.diverging, p.cc, p.abi.as_ref().expect("lowered signature"))
            }
            CallKind::Indirect(_, sig) => {
                let (pt, lw) = self.helpers.sigs.iter().find(|(_, v)| v.0 == *sig).map(|(k, v)| (*k, v.1.clone())).unwrap();
                let Some(TypeKind::Proc(ps)) = self.base_kind(pt) else { unreachable!() };
                use crate::types::table::CallConv as TC;
                let cc = match ps.cc {
                    TC::C => Cc::C,
                    TC::Contextless => Cc::Contextless,
                    TC::Odin => Cc::Odin,
                };
                owned = (ps.params.to_vec(), ps.results.to_vec(), lw);
                (&owned.0, &owned.1, false, cc, &owned.2)
            }
        };
        let n = lw.sig.params.len();
        let mut vals: Vec<Option<ValueId>> = vec![None; n];
        let mut extra: Vec<ValueId> = Vec::new();
        for (i, v) in evaluated.into_iter().enumerate() {
            if i < params.len() {
                let (pass, first) = &lw.params[i];
                let first = *first;
                let t = params[i];
                match pass {
                    Pass::Ignore => {}
                    Pass::Scalar(_) => vals[first as usize] = Some(Self::scalar(v)),
                    Pass::Parts(parts) => {
                        let m = self.mem_of(v, t);
                        for (k, x) in self.load_parts(m, t, parts).into_iter().enumerate() {
                            vals[first as usize + k] = Some(x);
                        }
                    }
                    Pass::Indirect => {
                        let m = self.mem_of(v, t);
                        let m = if cc == Cc::C {
                            // C: the callee owns (and may modify) a copy.
                            let s = self.temp(t);
                            let d = self.slot_addr(s);
                            let size = self.size(t);
                            self.copy(d, m, size);
                            d
                        } else {
                            m
                        };
                        vals[first as usize] = Some(m);
                    }
                }
            } else {
                // A small raw union (M7, see `small_vararg_record`): its bytes as one integer,
                // zero-extended to 32 bits.
                if tys[i].core() == Core::Struct {
                    let size = self.size(tys[i]);
                    let p = self.mem_of(v, tys[i]);
                    let x = match size {
                        1 | 2 => {
                            let ty = if size == 1 { Ty::I8 } else { Ty::I16 };
                            let x = self.load(ty, p, 0);
                            self.b.ins(InstKind::Cast { op: CastOp::Zext, from: ty, to: Ty::I32, a: x }, Ty::I32)
                        }
                        4 => self.load(Ty::I32, p, 0),
                        _ => self.load(Ty::I64, p, 0),
                    };
                    extra.push(x);
                    continue;
                }
                // C default argument promotions for variadic arguments.
                let t = self.mt(tys[i]);
                let v = Self::scalar(v);
                let v = match t.core() {
                    Core::F32 => self.b.ins(InstKind::Cast { op: CastOp::FPromote, from: Ty::F32, to: Ty::F64, a: v }, Ty::F64),
                    Core::Bool => self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I32, a: v }, Ty::I32),
                    Core::Int(it) if it.bits() < 32 => {
                        let op = if it.signed() { CastOp::Sext } else { CastOp::Zext };
                        let from = t.oir();
                        self.b.ins(InstKind::Cast { op, from, to: Ty::I32, a: v }, Ty::I32)
                    }
                    _ => v,
                };
                extra.push(v);
            }
        }
        // Result storage passed by address.
        let mut sret_slot = None;
        let mut out_slots: Vec<SlotId> = Vec::new();
        if lw.sig.sret {
            let rt = match &lw.results {
                Results::Tuple { tuple, .. } => *tuple,
                _ => *results.last().unwrap(),
            };
            let s = self.temp(rt);
            vals[0] = Some(self.slot_addr(s));
            sret_slot = Some(s);
        }
        if let Results::Split { out, .. } = &lw.results {
            for (k, &o) in out.iter().enumerate() {
                let s = self.temp(results[k]);
                vals[o as usize] = Some(self.slot_addr(s));
                out_slots.push(s);
            }
        }
        if let Some(c) = lw.ctx {
            // Subset mode (no runtime): Odin procedures receive a null context.
            let ctx = match self.ctx {
                Some(l) => self.local_get(l, Ty::Ptr),
                None => self.iconst(Ty::Ptr, 0),
            };
            vals[c as usize] = Some(ctx);
        }
        // Fillers carry zero.
        let mut flat = Vec::with_capacity(n + extra.len());
        for (k, v) in vals.into_iter().enumerate() {
            let v = match v {
                Some(v) => v,
                None => {
                    let ty = lw.sig.params[k].ty;
                    self.zero(ty)
                }
            };
            flat.push(v);
        }
        flat.extend(extra);
        let ret_ty = lw.sig.ret.map(|r| r.ty);
        let first = match kind {
            CallKind::Direct(pid) => match self.callees[pid] {
                Callee::Func(func) => self.b.call_func(func, &flat, ret_ty),
                Callee::Extern(ext) => self.b.call_extern(ext, &flat, n, ret_ty),
            },
            CallKind::Indirect(kept, sig) => {
                let f = self.restore(kept);
                let f = Self::scalar(f);
                self.b.call_indirect(f, sig, &flat, ret_ty)
            }
        };
        let mut regs: Vec<ValueId> = first.into_iter().collect();
        for (k, r) in lw.sig.rets.iter().enumerate() {
            regs.push(self.b.ins(InstKind::CallResult { idx: k as u32 + 1 }, r.ty));
        }
        if diverging {
            self.b.terminate(Term::Unreachable);
            return Vec::new();
        }
        // Rebuild the source-level results.
        let one = |s: &mut Self, rp: &RetPass, t: TypeId, regs: &[ValueId]| -> V {
            match rp {
                RetPass::Void => s.zero_value(t),
                RetPass::Scalar(_) => V::S(regs[0]),
                RetPass::Parts(parts) => {
                    let slot = s.temp_parts(t, parts);
                    let p = s.slot_addr(slot);
                    for (part, &r) in parts.iter().zip(regs) {
                        s.store_at(part.ty, p, part.off, r);
                    }
                    V::M(p)
                }
                RetPass::Sret => V::M(s.slot_addr(sret_slot.unwrap())),
            }
        };
        match &lw.results {
            Results::Single(_) if results.is_empty() => Vec::new(),
            Results::Single(rp) => vec![(one(self, rp, results[0], &regs), results[0])],
            Results::Tuple { tuple, offsets, ret } => {
                let tv = one(self, ret, *tuple, &regs);
                let V::M(tp) = tv else { unreachable!("tuple results are in memory") };
                results
                    .iter()
                    .zip(offsets)
                    .map(|(&t, &off)| {
                        let a = self.ptr_add(tp, off);
                        (self.load_mem(a, t), t)
                    })
                    .collect()
            }
            Results::Split { last, .. } => {
                let mut out: Vec<(V, TypeId)> = Vec::new();
                for (k, &s) in out_slots.iter().enumerate() {
                    let p = self.slot_addr(s);
                    out.push((self.load_mem(p, results[k]), results[k]));
                }
                let lt = *results.last().unwrap();
                out.push((one(self, last, lt, &regs), lt));
                out
            }
        }
    }
}
