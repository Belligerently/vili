//! Lowering of the checked AST to OIR.
//!
//! The lowering reads the checker's side tables and never re-derives a semantic fact.
//! Control-flow shapes follow the official compiler's LLVM lowering so that
//! evaluation order and edge cases agree (see comments at each construct):
//! * range loops re-evaluate the upper bound every iteration and, for `..=`, test
//!   `value != upper` before incrementing so `0..=MAX` terminates;
//! * `%%` on signed integers is `r = a % b; if r != 0 && sign(r) != sign(b) { r += b }`;
//! * `&&`, `||` and the ternary forms are short-circuiting;
//! * `switch` tests cases in source order, the default clause is taken last, and
//!   `fallthrough` jumps to the next clause's body.

use crate::ast::*;
use crate::check::{CallTarget, Cc, Checked, Storage, SymKind};
use crate::types::{ConstVal, Type};
use oir::{
    AbiParam, BinOp, BlockId, CallConv, CastOp, DataId, Ext, ExternId, FloatCC, FuncBuilder, FuncId, GlobalId, InstKind, IntCC, Linkage, LocalId, Sig, Term,
    Ty, UnOp, ValueId,
};
use std::collections::HashMap;

/// Name of the C entry point emitted in subset mode.
pub const ENTRY: &str = "main";

#[derive(Clone, Copy)]
enum Callee {
    Func(FuncId),
    Extern(ExternId),
}

pub fn lower(file: &File, ck: &Checked) -> oir::Module {
    let mut m = oir::Module { name: "main".into(), ..Default::default() };
    // Item ids are assigned in checker order (declaration order), so they are stable.
    let mut callees = Vec::with_capacity(ck.procs.len());
    let mut nfuncs = 0u32;
    for p in &ck.procs {
        if p.foreign {
            m.externs.push(oir::Extern { name: p.link_name.clone(), sig: sig_of(p), variadic: p.c_vararg });
            callees.push(Callee::Extern(ExternId(m.externs.len() as u32 - 1)));
        } else {
            callees.push(Callee::Func(FuncId(nfuncs)));
            nfuncs += 1;
        }
    }
    for g in &ck.globals {
        let ty = g.ty.oir();
        let init = match &g.init {
            Some(v) => const_bits(ty, v),
            None => 0,
        };
        m.globals.push(oir::Global { name: g.link_name.clone(), ty, init });
    }
    let mut strings: HashMap<Vec<u8>, DataId> = HashMap::new();
    for (pid, p) in ck.procs.iter().enumerate() {
        let Some(di) = p.decl else { continue };
        let Decl::Proc { lit, .. } = &file.decls[di] else { unreachable!() };
        let linkage = if p.export { Linkage::Export } else { Linkage::Local };
        let b = FuncBuilder::new(p.link_name.clone(), sig_of(p), linkage);
        let mut l = Lower { ck, m: &mut m, callees: &callees, strings: &mut strings, b, locals: HashMap::new(), targets: Vec::new(), ctx: None };
        for (i, &s) in p.param_syms.iter().enumerate() {
            l.locals.insert(s, LocalId(i as u32));
        }
        if p.cc == Cc::Odin {
            l.ctx = Some(LocalId(p.params.len() as u32));
        }
        l.stmts(&lit.body.as_ref().unwrap().stmts);
        if l.b.is_open() {
            // Falling off the end: only reachable for procedures without a result
            // (the checker rejects a missing return otherwise).
            l.b.terminate(if p.result.is_none() { Term::Ret(None) } else { Term::Unreachable });
        }
        let f = l.b.finish();
        debug_assert_eq!(
            m.funcs.len(),
            match callees[pid] {
                Callee::Func(f) => f.index(),
                _ => unreachable!(),
            }
        );
        m.funcs.push(f);
    }
    // Subset-mode entry point: C `main` calls the Odin `main` with a null context.
    let Callee::Func(odin_main) = callees[ck.main_proc] else { unreachable!() };
    let mut b = FuncBuilder::new(ENTRY.into(), Sig { params: vec![], ret: Some(AbiParam::new(Ty::I32)), cc: CallConv::C }, Linkage::Export);
    let null = b.ins(InstKind::Iconst { ty: Ty::Ptr, imm: 0 }, Ty::Ptr);
    b.call(InstKind::Call { func: odin_main, args: vec![null] }, None);
    let zero = b.ins(InstKind::Iconst { ty: Ty::I32, imm: 0 }, Ty::I32);
    b.terminate(Term::Ret(Some(zero)));
    m.funcs.push(b.finish());
    m
}

fn abi_param(t: Type, cc: Cc) -> AbiParam {
    let ty = t.oir();
    let ext = if cc == Cc::C && matches!(ty, Ty::I8 | Ty::I16) { if t.signed() { Ext::Sext } else { Ext::Zext } } else { Ext::None };
    AbiParam { ty, ext }
}

fn sig_of(p: &crate::check::ProcInfo) -> Sig {
    let mut params: Vec<AbiParam> = p.params.iter().map(|t| abi_param(*t, p.cc)).collect();
    let cc = match p.cc {
        Cc::Odin => {
            params.push(AbiParam::new(Ty::Ptr));
            CallConv::Odin
        }
        Cc::C => CallConv::C,
    };
    Sig { params, ret: p.result.map(|t| abi_param(t, p.cc)), cc }
}

fn mask(ty: Ty, v: u64) -> u64 {
    if ty.bits() >= 64 { v } else { v & ((1u64 << ty.bits()) - 1) }
}

fn const_bits(ty: Ty, v: &ConstVal) -> u64 {
    match v {
        ConstVal::Int(i) => mask(ty, i.to_i128().expect("typed integer constant fits in 64 bits") as u64),
        ConstVal::Bool(b) => *b as u64,
        ConstVal::Float(f) => match ty {
            Ty::F32 => (f.to_f64() as f32).to_bits() as u64,
            _ => f.to_f64().to_bits(),
        },
        ConstVal::Str(_) => panic!("string constant has no bit pattern"),
    }
}

struct Target {
    label: Option<String>,
    brk: BlockId,
    cont: Option<BlockId>,
    /// False for labeled `if`/blocks, which only `break label` can target.
    unlabeled: bool,
}

struct Lower<'a> {
    ck: &'a Checked,
    m: &'a mut oir::Module,
    callees: &'a [Callee],
    strings: &'a mut HashMap<Vec<u8>, DataId>,
    b: FuncBuilder,
    locals: HashMap<usize, LocalId>,
    targets: Vec<Target>,
    ctx: Option<LocalId>,
}

impl<'a> Lower<'a> {
    fn ty(&self, e: &Expr) -> Type {
        self.ck.types[e.id as usize]
    }

    /// Code after a terminator (e.g. statements following `return`) goes into a fresh,
    /// unreachable block.
    fn ensure_open(&mut self) {
        if !self.b.is_open() {
            let blk = self.b.new_block();
            self.b.switch_to(blk);
        }
    }

    fn jump(&mut self, to: BlockId) {
        if self.b.is_open() {
            self.b.terminate(Term::Jump(to));
        }
    }

    fn iconst(&mut self, ty: Ty, v: u64) -> ValueId {
        self.b.ins(InstKind::Iconst { ty, imm: mask(ty, v) }, ty)
    }

    fn constant(&mut self, t: Type, v: &ConstVal) -> ValueId {
        let t = if t.is_untyped() && t != Type::UntypedString { t.default_type() } else { t };
        match v {
            ConstVal::Str(s) => {
                let mut bytes = s.to_vec();
                bytes.push(0);
                let next = self.strings.len();
                let id = *self.strings.entry(bytes.clone()).or_insert_with(|| DataId(next as u32));
                if id.index() == self.m.data.len() {
                    self.m.data.push(oir::Data { name: format!("main.$str{}", id.0), bytes });
                }
                self.b.ins(InstKind::DataAddr(id), Ty::Ptr)
            }
            ConstVal::Float(f) => {
                let ty = t.oir();
                if ty.is_float() {
                    self.b.ins(InstKind::Fconst { ty, value: f.to_f64() }, ty)
                } else {
                    // A float constant converted to an integer type (checked integral).
                    let i = f.as_integer().and_then(|i| i.to_i128()).expect("integral constant");
                    self.iconst(ty, i as u64)
                }
            }
            ConstVal::Int(i) if t.is_float() => {
                let ty = t.oir();
                self.b.ins(InstKind::Fconst { ty, value: i.to_f64() }, ty)
            }
            _ => {
                let ty = t.oir();
                let bits = const_bits(ty, v);
                self.iconst(ty, bits)
            }
        }
    }

    // ------------------------------------------------------------- statements

    fn stmts(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.stmt(s);
        }
    }

    fn sym_local(&mut self, name: &Name) -> Option<LocalId> {
        let sid = *self.ck.decl_syms.get(&name.span.lo)?;
        if name.name == "_" {
            return None;
        }
        let SymKind::Var { ty, storage: Storage::Local, .. } = &self.ck.syms[sid].kind else { return None };
        let l = self.b.new_local(ty.oir());
        self.locals.insert(sid, l);
        Some(l)
    }

    fn stmt(&mut self, s: &Stmt) {
        self.ensure_open();
        match &s.kind {
            StmtKind::Expr(e) => {
                self.expr_any(e);
            }
            StmtKind::Const { .. } => {}
            StmtKind::Var { names, values, .. } => {
                // All values are evaluated before any variable is initialised.
                let refs: Vec<&Expr> = values.iter().collect();
                let vals: Vec<Option<ValueId>> = self.eval_list(&refs).into_iter().map(Some).collect();
                for (i, n) in names.iter().enumerate() {
                    let Some(l) = self.sym_local(n) else { continue };
                    let v = match vals.get(i) {
                        Some(Some(v)) => *v,
                        _ => {
                            let ty = self.b.func.locals[l.index()];
                            self.zero(ty)
                        }
                    };
                    self.b.ins_void(InstKind::LocalSet(l, v));
                }
            }
            StmtKind::Assign { lhs, op: None, rhs, .. } => {
                let refs: Vec<&Expr> = rhs.iter().collect();
                let vals = self.eval_list(&refs);
                for (l, v) in lhs.iter().zip(vals) {
                    self.store(l, v);
                }
            }
            StmtKind::Assign { lhs, op: Some(op), rhs, .. } => {
                let target = strip(&lhs[0]);
                let t = self.ty(target);
                // Upstream evaluates the right-hand side before loading the target
                // (`g += f()` sees f's write to g).
                let b = self.expr(&rhs[0]);
                let a = self.load_ident(target);
                let rt = self.ty(&rhs[0]);
                let v = self.arith(*op, t, rt, a, b);
                self.store(target, v);
            }
            StmtKind::If { init, cond, then_, else_ } => {
                if let Some(i) = init {
                    self.stmt(i);
                }
                let then_b = self.b.new_block();
                let else_b = self.b.new_block();
                let done = self.b.new_block();
                self.branch(cond, then_b, else_b);
                self.b.switch_to(then_b);
                self.stmts(&then_.stmts);
                self.jump(done);
                self.b.switch_to(else_b);
                if let Some(e) = else_ {
                    self.stmt(e);
                }
                self.jump(done);
                self.b.switch_to(done);
            }
            StmtKind::For { label, init, cond, post, body } => {
                if let Some(i) = init {
                    self.stmt(i);
                }
                let head = self.b.new_block();
                let body_b = self.b.new_block();
                let post_b = self.b.new_block();
                let done = self.b.new_block();
                self.jump(head);
                self.b.switch_to(head);
                match cond {
                    Some(c) => self.branch(c, body_b, done),
                    None => self.b.terminate(Term::Jump(body_b)),
                }
                self.b.switch_to(body_b);
                self.targets.push(Target { label: label.as_ref().map(|l| l.name.clone()), brk: done, cont: Some(post_b), unlabeled: true });
                self.stmts(&body.stmts);
                self.targets.pop();
                self.jump(post_b);
                self.b.switch_to(post_b);
                if let Some(p) = post {
                    self.stmt(p);
                }
                self.jump(head);
                self.b.switch_to(done);
            }
            StmtKind::ForRange { label, var, lo, hi, inclusive, body } => self.range_loop(label, var, lo, hi, *inclusive, body),
            StmtKind::Switch { label, init, tag, clauses } => {
                if let Some(i) = init {
                    self.stmt(i);
                }
                self.switch(label, tag.as_ref(), clauses);
            }
            StmtKind::Return(v) => {
                let v = v.as_ref().map(|e| self.expr(e));
                self.b.terminate(Term::Ret(v));
            }
            StmtKind::Break(label) | StmtKind::Continue(label) => {
                let is_break = matches!(s.kind, StmtKind::Break(_));
                let t = self
                    .targets
                    .iter()
                    .rev()
                    .find(|t| match label {
                        Some(l) => t.label.as_deref() == Some(l.name.as_str()),
                        None => t.unlabeled && (is_break || t.cont.is_some()),
                    })
                    .expect("checked branch target");
                let to = if is_break { t.brk } else { t.cont.unwrap() };
                self.b.terminate(Term::Jump(to));
            }
            StmtKind::Fallthrough => unreachable!("fallthrough is handled by the switch lowering"),
            StmtKind::Block(b) => self.stmts(&b.stmts),
            StmtKind::Labeled { label, stmt } => {
                let done = self.b.new_block();
                self.targets.push(Target { label: Some(label.name.clone()), brk: done, cont: None, unlabeled: false });
                self.stmt(stmt);
                self.targets.pop();
                self.jump(done);
                self.b.switch_to(done);
            }
        }
    }

    fn zero(&mut self, ty: Ty) -> ValueId {
        if ty.is_float() { self.b.ins(InstKind::Fconst { ty, value: 0.0 }, ty) } else { self.iconst(ty, 0) }
    }

    fn store(&mut self, target: &Expr, v: ValueId) {
        let target = strip(target);
        let Some(sid) = self.ck.idents[target.id as usize] else {
            return; // `_ = x`: the value is evaluated and discarded.
        };
        match &self.ck.syms[sid].kind {
            SymKind::Var { storage: Storage::Local, .. } => {
                let l = self.locals[&sid];
                self.b.ins_void(InstKind::LocalSet(l, v));
            }
            SymKind::Var { storage: Storage::Global(g), .. } => {
                self.b.ins_void(InstKind::GlobalSet(GlobalId(*g as u32), v));
            }
            _ => unreachable!("checked assignment target"),
        }
    }

    fn load_ident(&mut self, e: &Expr) -> ValueId {
        let sid = self.ck.idents[e.id as usize].expect("resolved identifier");
        match &self.ck.syms[sid].kind {
            SymKind::Var { storage: Storage::Local, ty, .. } => {
                let l = self.locals[&sid];
                self.b.ins(InstKind::LocalGet(l), ty.oir())
            }
            SymKind::Var { storage: Storage::Global(g), ty, .. } => self.b.ins(InstKind::GlobalGet(GlobalId(*g as u32)), ty.oir()),
            other => unreachable!("identifier without storage: {other:?}"),
        }
    }

    /// Mirrors the official `lb_build_range_interval`.
    fn range_loop(&mut self, label: &Option<Name>, var: &Option<Name>, lo: &Expr, hi: &Expr, inclusive: bool, body: &Block) {
        let t = self.ty(lo);
        let ty = t.oir();
        let lov = self.expr(lo);
        let value = self.b.new_local(ty);
        let upper = self.b.new_local(ty);
        self.b.ins_void(InstKind::LocalSet(value, lov));
        let head = self.b.new_block();
        let body_b = self.b.new_block();
        let check = self.b.new_block();
        let post = self.b.new_block();
        let done = self.b.new_block();
        self.jump(head);
        self.b.switch_to(head);
        let up = self.expr(hi);
        self.b.ins_void(InstKind::LocalSet(upper, up));
        let cur = self.b.ins(InstKind::LocalGet(value), ty);
        let cc = match (inclusive, t.signed()) {
            (false, true) => IntCC::Slt,
            (false, false) => IntCC::Ult,
            (true, true) => IntCC::Sle,
            (true, false) => IntCC::Ule,
        };
        let c = self.b.ins(InstKind::Icmp { cc, ty, a: cur, b: up }, Ty::I8);
        self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        self.b.switch_to(body_b);
        if let Some(v) = var
            && let Some(l) = self.sym_local(v)
        {
            let cur = self.b.ins(InstKind::LocalGet(value), ty);
            self.b.ins_void(InstKind::LocalSet(l, cur));
        }
        let cont = if inclusive { check } else { post };
        self.targets.push(Target { label: label.as_ref().map(|l| l.name.clone()), brk: done, cont: Some(cont), unlabeled: true });
        self.stmts(&body.stmts);
        self.targets.pop();
        self.jump(cont);
        // `..=`: stop when the value reached the bound, so the increment cannot wrap.
        self.b.switch_to(check);
        if inclusive {
            let cur = self.b.ins(InstKind::LocalGet(value), ty);
            let up = self.b.ins(InstKind::LocalGet(upper), ty);
            let ne = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a: cur, b: up }, Ty::I8);
            self.b.terminate(Term::Br { cond: ne, then_: post, else_: done });
        } else {
            self.b.terminate(Term::Unreachable);
        }
        self.b.switch_to(post);
        let cur = self.b.ins(InstKind::LocalGet(value), ty);
        let one = self.iconst(ty, 1);
        let next = self.b.ins(InstKind::Bin { op: BinOp::Add, ty, a: cur, b: one }, ty);
        self.b.ins_void(InstKind::LocalSet(value, next));
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(done);
    }

    fn switch(&mut self, label: &Option<Name>, tag: Option<&Expr>, clauses: &[CaseClause]) {
        let tag_info = tag.map(|t| {
            let ty = self.ty(t);
            let v = self.expr(t);
            let l = self.b.new_local(ty.oir());
            self.b.ins_void(InstKind::LocalSet(l, v));
            (ty, l)
        });
        let bodies: Vec<BlockId> = clauses.iter().map(|_| self.b.new_block()).collect();
        let done = self.b.new_block();
        let default = clauses.iter().position(|c| c.items.is_empty());
        for (ci, cl) in clauses.iter().enumerate() {
            for item in &cl.items {
                let next = self.b.new_block();
                let cond = match (item, tag_info) {
                    (CaseItem::Single(e), None) => self.expr(e),
                    (CaseItem::Single(e), Some((t, l))) => {
                        let v = self.expr(e);
                        let tv = self.b.ins(InstKind::LocalGet(l), t.oir());
                        self.compare(BinaryOp::Eq, t, tv, v)
                    }
                    (CaseItem::Range { lo, hi, inclusive }, Some((t, l))) => {
                        // lo <= tag && tag < hi (or <= hi); both bounds are evaluated.
                        let bounds = self.eval_list(&[lo, hi]);
                        let (lv, hv) = (bounds[0], bounds[1]);
                        let tv = self.b.ins(InstKind::LocalGet(l), t.oir());
                        let c1 = self.compare(BinaryOp::LtEq, t, lv, tv);
                        let tv2 = self.b.ins(InstKind::LocalGet(l), t.oir());
                        let c2 = self.compare(if *inclusive { BinaryOp::LtEq } else { BinaryOp::Lt }, t, tv2, hv);
                        self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: c1, b: c2 }, Ty::I8)
                    }
                    (CaseItem::Range { .. }, None) => unreachable!("checked"),
                };
                self.b.terminate(Term::Br { cond, then_: bodies[ci], else_: next });
                self.b.switch_to(next);
            }
        }
        self.jump(default.map_or(done, |d| bodies[d]));
        self.targets.push(Target { label: label.as_ref().map(|l| l.name.clone()), brk: done, cont: None, unlabeled: true });
        for (ci, cl) in clauses.iter().enumerate() {
            self.b.switch_to(bodies[ci]);
            let falls = matches!(cl.body.last().map(|s| &s.kind), Some(StmtKind::Fallthrough));
            let n = if falls { cl.body.len() - 1 } else { cl.body.len() };
            self.stmts(&cl.body[..n]);
            // `fallthrough` in the last clause leaves the switch (accepted upstream).
            let to = if falls { bodies.get(ci + 1).copied().unwrap_or(done) } else { done };
            self.jump(to);
        }
        self.targets.pop();
        self.b.switch_to(done);
    }

    fn branch(&mut self, cond: &Expr, then_: BlockId, else_: BlockId) {
        let c = self.expr(cond);
        self.b.terminate(Term::Br { cond: c, then_, else_ });
    }

    // ------------------------------------------------------------- expressions

    /// Does evaluating `e` create blocks (short-circuit, ternary, diverging call)?
    fn has_cf(&self, e: &Expr) -> bool {
        if self.ck.consts[e.id as usize].is_some() {
            return false;
        }
        match &e.kind {
            ExprKind::Paren(x) | ExprKind::Unary { x, .. } | ExprKind::Cast { x, .. } => self.has_cf(x),
            ExprKind::Binary { op: BinaryOp::CmpAnd | BinaryOp::CmpOr, .. } | ExprKind::Ternary { .. } => true,
            ExprKind::Binary { l, r, .. } => self.has_cf(l) || self.has_cf(r),
            ExprKind::Call { args, .. } => {
                let diverging = matches!(self.ck.calls[e.id as usize], Some(CallTarget::Proc(p)) if self.ck.procs[p].diverging);
                diverging || args.iter().any(|a| self.has_cf(a))
            }
            _ => false,
        }
    }

    /// Evaluate expressions left to right. OIR values are block-local, so a value that must
    /// survive the evaluation of a later operand that creates blocks is kept in a local.
    fn eval_list(&mut self, es: &[&Expr]) -> Vec<ValueId> {
        let mut kept: Vec<Result<ValueId, LocalId>> = Vec::with_capacity(es.len());
        for (i, e) in es.iter().enumerate() {
            let v = self.expr(e);
            if es[i + 1..].iter().any(|x| self.has_cf(x)) {
                let ty = self.b.func.value_types[v.index()];
                let l = self.b.new_local(ty);
                self.b.ins_void(InstKind::LocalSet(l, v));
                kept.push(Err(l));
            } else {
                kept.push(Ok(v));
            }
        }
        kept.into_iter()
            .map(|k| match k {
                Ok(v) => v,
                Err(l) => {
                    let ty = self.b.func.locals[l.index()];
                    self.b.ins(InstKind::LocalGet(l), ty)
                }
            })
            .collect()
    }

    fn expr(&mut self, e: &Expr) -> ValueId {
        self.expr_any(e).expect("expression produces a value")
    }

    fn expr_any(&mut self, e: &Expr) -> Option<ValueId> {
        self.ensure_open();
        if let Some(v) = &self.ck.consts[e.id as usize] {
            let t = self.ty(e);
            return Some(self.constant(t, v));
        }
        let t = self.ty(e);
        Some(match &e.kind {
            ExprKind::Paren(x) => return self.expr_any(x),
            ExprKind::Ident(_) => self.load_ident(e),
            ExprKind::Unary { op, x } => {
                let v = self.expr(x);
                let ty = t.oir();
                match op {
                    UnaryOp::Pos => v,
                    UnaryOp::Neg if t.is_float() => self.b.ins(InstKind::Un { op: UnOp::FNeg, ty, a: v }, ty),
                    UnaryOp::Neg => self.b.ins(InstKind::Un { op: UnOp::Neg, ty, a: v }, ty),
                    UnaryOp::Not | UnaryOp::BitNot if t.is_boolean() => {
                        let one = self.iconst(Ty::I8, 1);
                        self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I8, a: v, b: one }, Ty::I8)
                    }
                    UnaryOp::BitNot => self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: v }, ty),
                    UnaryOp::Not => unreachable!("checked"),
                }
            }
            ExprKind::Binary { op: op @ (BinaryOp::CmpAnd | BinaryOp::CmpOr), l, r, .. } => {
                let res = self.b.new_local(Ty::I8);
                let lv = self.expr(l);
                self.b.ins_void(InstKind::LocalSet(res, lv));
                let rhs_b = self.b.new_block();
                let done = self.b.new_block();
                let (then_, else_) = if *op == BinaryOp::CmpAnd { (rhs_b, done) } else { (done, rhs_b) };
                self.b.terminate(Term::Br { cond: lv, then_, else_ });
                self.b.switch_to(rhs_b);
                let rv = self.expr(r);
                self.b.ins_void(InstKind::LocalSet(res, rv));
                self.jump(done);
                self.b.switch_to(done);
                self.b.ins(InstKind::LocalGet(res), Ty::I8)
            }
            ExprKind::Binary { op, l, r, .. } => {
                let lt = self.ty(l);
                let rt = self.ty(r);
                let ab = self.eval_list(&[l.as_ref(), r.as_ref()]);
                let (a, b) = (ab[0], ab[1]);
                if op.is_comparison() {
                    let ot = if lt.is_untyped() { rt } else { lt };
                    self.compare(*op, ot, a, b)
                } else {
                    self.arith(*op, t, rt, a, b)
                }
            }
            ExprKind::Ternary { cond, then_, else_ } => {
                let ty = t.oir();
                let res = self.b.new_local(ty);
                let tb = self.b.new_block();
                let eb = self.b.new_block();
                let done = self.b.new_block();
                self.branch(cond, tb, eb);
                for (blk, x) in [(tb, then_), (eb, else_)] {
                    self.b.switch_to(blk);
                    let v = self.expr(x);
                    self.b.ins_void(InstKind::LocalSet(res, v));
                    self.jump(done);
                }
                self.b.switch_to(done);
                self.b.ins(InstKind::LocalGet(res), ty)
            }
            ExprKind::Cast { x, .. } => {
                let from = self.ty(x);
                let v = self.expr(x);
                self.convert(from, t, v)
            }
            ExprKind::Call { args, .. } => match self.ck.calls[e.id as usize].clone().expect("checked call") {
                CallTarget::Convert(to) => {
                    let from = self.ty(&args[0]);
                    let v = self.expr(&args[0]);
                    self.convert(from, to, v)
                }
                CallTarget::Proc(pid) => return self.call(pid, args),
            },
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::HexFloat(_) | ExprKind::Rune(_) | ExprKind::Str(_) => {
                unreachable!("literal without a constant value")
            }
        })
    }

    fn call(&mut self, pid: usize, args: &[Expr]) -> Option<ValueId> {
        let p = &self.ck.procs[pid];
        let nfixed = p.params.len();
        let ret = p.result.map(|t| t.oir());
        let diverging = p.diverging;
        let target_cc = p.cc;
        let refs: Vec<&Expr> = args.iter().collect();
        let evaluated = self.eval_list(&refs);
        let mut vals = Vec::with_capacity(args.len() + 1);
        for (i, (a, v)) in args.iter().zip(evaluated).enumerate() {
            if i < nfixed {
                vals.push(v);
            } else {
                // C default argument promotions for variadic arguments.
                let t = self.ty(a);
                let v = match t {
                    Type::F32 => self.b.ins(InstKind::Cast { op: CastOp::FPromote, from: Ty::F32, to: Ty::F64, a: v }, Ty::F64),
                    Type::Bool => self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I32, a: v }, Ty::I32),
                    Type::Int(it) if it.bits() < 32 => {
                        let op = if it.signed() { CastOp::Sext } else { CastOp::Zext };
                        let from = t.oir();
                        self.b.ins(InstKind::Cast { op, from, to: Ty::I32, a: v }, Ty::I32)
                    }
                    _ => v,
                };
                vals.push(v);
            }
        }
        if target_cc == Cc::Odin {
            let ctx = match self.ctx {
                Some(l) => self.b.ins(InstKind::LocalGet(l), Ty::Ptr),
                None => self.iconst(Ty::Ptr, 0),
            };
            vals.push(ctx);
        }
        let r = match self.callees[pid] {
            Callee::Func(func) => self.b.call(InstKind::Call { func, args: vals }, ret),
            Callee::Extern(ext) => self.b.call(InstKind::CallExtern { ext, args: vals, fixed: nfixed }, ret),
        };
        if diverging {
            self.b.terminate(Term::Unreachable);
        }
        r
    }

    fn compare(&mut self, op: BinaryOp, t: Type, a: ValueId, b: ValueId) -> ValueId {
        let ty = t.oir();
        if t.is_float() {
            let cc = match op {
                BinaryOp::Eq => FloatCC::Eq,
                BinaryOp::NotEq => FloatCC::Ne,
                BinaryOp::Lt => FloatCC::Lt,
                BinaryOp::LtEq => FloatCC::Le,
                BinaryOp::Gt => FloatCC::Gt,
                BinaryOp::GtEq => FloatCC::Ge,
                _ => unreachable!(),
            };
            return self.b.ins(InstKind::Fcmp { cc, ty, a, b }, Ty::I8);
        }
        let s = t.signed();
        let cc = match op {
            BinaryOp::Eq => IntCC::Eq,
            BinaryOp::NotEq => IntCC::Ne,
            BinaryOp::Lt => {
                if s {
                    IntCC::Slt
                } else {
                    IntCC::Ult
                }
            }
            BinaryOp::LtEq => {
                if s {
                    IntCC::Sle
                } else {
                    IntCC::Ule
                }
            }
            BinaryOp::Gt => {
                if s {
                    IntCC::Sgt
                } else {
                    IntCC::Ugt
                }
            }
            BinaryOp::GtEq => {
                if s {
                    IntCC::Sge
                } else {
                    IntCC::Uge
                }
            }
            _ => unreachable!(),
        };
        self.b.ins(InstKind::Icmp { cc, ty, a, b }, Ty::I8)
    }

    /// Arithmetic on two already-evaluated operands of type `t` (shift amounts may differ).
    fn arith(&mut self, op: BinaryOp, t: Type, _amount_ty: Type, a: ValueId, b: ValueId) -> ValueId {
        let ty = t.oir();
        let bin = |s: &mut Self, op: BinOp, a, b| s.b.ins(InstKind::Bin { op, ty, a, b }, ty);
        if t.is_float() {
            let fop = match op {
                BinaryOp::Add => BinOp::FAdd,
                BinaryOp::Sub => BinOp::FSub,
                BinaryOp::Mul => BinOp::FMul,
                BinaryOp::Quo => BinOp::FDiv,
                _ => unreachable!("checked float operator"),
            };
            return bin(self, fop, a, b);
        }
        let s = t.signed();
        match op {
            BinaryOp::Add => bin(self, BinOp::Add, a, b),
            BinaryOp::Sub => bin(self, BinOp::Sub, a, b),
            BinaryOp::Mul => bin(self, BinOp::Mul, a, b),
            BinaryOp::Quo => bin(self, if s { BinOp::SDiv } else { BinOp::UDiv }, a, b),
            BinaryOp::Mod => bin(self, if s { BinOp::SRem } else { BinOp::URem }, a, b),
            BinaryOp::ModMod if !s => bin(self, BinOp::URem, a, b),
            BinaryOp::ModMod => {
                // r = a % b; r + (b if r != 0 && sign(r) != sign(b) else 0)
                let r = bin(self, BinOp::SRem, a, b);
                let zero = self.iconst(ty, 0);
                let nz = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a: r, b: zero }, Ty::I8);
                let x = bin(self, BinOp::Xor, r, b);
                let neg = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty, a: x, b: zero }, Ty::I8);
                let c = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: nz, b: neg }, Ty::I8);
                let cw = if ty == Ty::I8 { c } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: ty, a: c }, ty) };
                let m = self.b.ins(InstKind::Un { op: UnOp::Neg, ty, a: cw }, ty);
                let adj = bin(self, BinOp::And, b, m);
                bin(self, BinOp::Add, r, adj)
            }
            BinaryOp::And => bin(self, BinOp::And, a, b),
            BinaryOp::Or => bin(self, BinOp::Or, a, b),
            BinaryOp::Xor => bin(self, BinOp::Xor, a, b),
            BinaryOp::AndNot => {
                let nb = if t.is_boolean() {
                    let one = self.iconst(Ty::I8, 1);
                    bin(self, BinOp::Xor, b, one)
                } else {
                    self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: b }, ty)
                };
                bin(self, BinOp::And, a, nb)
            }
            BinaryOp::Shl => bin(self, BinOp::Shl, a, b),
            BinaryOp::Shr => bin(self, if s { BinOp::AShr } else { BinOp::LShr }, a, b),
            _ => unreachable!("not an arithmetic operator"),
        }
    }

    fn convert(&mut self, from: Type, to: Type, v: ValueId) -> ValueId {
        let (ft, tt) = (from.oir(), to.oir());
        let cast = |s: &mut Self, op: CastOp| s.b.ins(InstKind::Cast { op, from: ft, to: tt, a: v }, tt);
        match (from.is_float(), to.is_float()) {
            (true, true) => match (ft, tt) {
                (Ty::F32, Ty::F64) => cast(self, CastOp::FPromote),
                (Ty::F64, Ty::F32) => cast(self, CastOp::FDemote),
                _ => v,
            },
            (false, true) => cast(self, if from.signed() { CastOp::SIntToF } else { CastOp::UIntToF }),
            (true, false) => cast(self, if to.signed() { CastOp::FToSInt } else { CastOp::FToUInt }),
            (false, false) => {
                if ft.bits() == tt.bits() {
                    v
                } else if ft.bits() > tt.bits() {
                    cast(self, CastOp::Trunc)
                } else if from.signed() {
                    cast(self, CastOp::Sext)
                } else {
                    // Unsigned integers and booleans (0 or 1) zero-extend.
                    cast(self, CastOp::Zext)
                }
            }
        }
    }
}

fn strip(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Paren(x) => strip(x),
        _ => e,
    }
}
