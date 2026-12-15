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
//!   `fallthrough` jumps to the next clause's body;
//! * `return` evaluates its values, stores them (named results, out-pointers, the sret
//!   buffer), then runs the deferred statements, then returns the values evaluated before
//!   the defers (`lb_build_return_stmt`).
//!
//! M3B: values of aggregate types (strings, arrays, slices, structs, unions) live in
//! memory and are handled by address ([`V::M`]); scalars are OIR values ([`V::S`]).
//! Variables of aggregate type, and scalar variables whose address is taken, live in
//! stack slots (globals: in statics); other scalars stay in OIR locals. Signatures come
//! from the checker's ABI lowering (`crate::abi`). OIR values are block-local, so a value
//! is never held across a construct that creates blocks (`has_cf`, `vals_list`, `keep`).

use crate::abi::{self, Part, Pass, Results, RetPass};
use crate::ast::*;
use crate::check::{Builtin, CallTarget, Cc, Checked, Selection, Storage, SymKind};
use crate::intern::FxHashMap;
use crate::intern::Sym;
use crate::types::{ConstVal, Core, IntTy, TypeId, TypeKind, TypeTable};
use oir::{
    AbiParam, AddrOf, BinOp, BlockId, CallConv, CastOp, DataId, ExternId, FloatCC, FuncBuilder, FuncId, GlobalId, InstKind, IntCC, Linkage, LocalId, Sig,
    SlotId, StaticId, Term, Ty, UnOp, ValueId,
};

/// Name of the C entry point emitted in subset mode.
pub const ENTRY: &str = "main";

#[derive(Clone, Copy)]
enum Callee {
    Func(FuncId),
    Extern(ExternId),
}

/// Where a variable lives.
#[derive(Clone, Copy, Debug)]
enum Var {
    /// A scalar in an OIR local.
    Reg(LocalId),
    /// In a stack slot.
    Slot(SlotId),
    /// At the address held in an OIR local (indirect parameters, `for &v in`, `switch &v in`).
    Ind(LocalId),
    /// A scalar global.
    Global(GlobalId),
    /// A global in a static.
    Static(StaticId),
}

/// A value: a scalar, or the address of an aggregate.
#[derive(Clone, Copy, Debug)]
enum V {
    S(ValueId),
    M(ValueId),
}

/// An assignable location.
#[derive(Clone, Copy, Debug)]
enum Place {
    Var(Var),
    Mem(ValueId),
    Discard,
}

/// A value kept across blocks: a scalar in a local, an aggregate copied to a slot.
#[derive(Clone, Copy, Debug)]
enum Kept {
    Reg(LocalId, Ty),
    Mem(SlotId),
}

/// Helper functions the lowering synthesizes on demand (ids after the entry point).
#[derive(Default)]
struct Helpers {
    str_cmp: bool,
}

const HELPER_STR_CMP: u32 = 1;

pub fn lower(file: &File, ck: &mut Checked) -> oir::Module {
    let mut tt = std::mem::take(&mut ck.tt);
    let m = lower_with(file, ck, &mut tt);
    ck.tt = tt;
    m
}

fn lower_with(file: &File, ck: &Checked, tt: &mut TypeTable) -> oir::Module {
    let mut m = oir::Module { name: "main".into(), ..Default::default() };
    // Item ids are assigned in checker order (declaration order), so they are stable.
    let mut callees = Vec::with_capacity(ck.procs.len());
    let mut nfuncs = 0u32;
    for p in &ck.procs {
        if p.foreign {
            m.externs.push(oir::Extern { name: p.link_name.clone(), sig: p.abi.as_ref().expect("lowered signature").sig.clone(), variadic: p.c_vararg });
            callees.push(Callee::Extern(ExternId(m.externs.len() as u32 - 1)));
        } else {
            callees.push(Callee::Func(FuncId(nfuncs)));
            nfuncs += 1;
        }
    }
    let mut strings: FxHashMap<Vec<u8>, DataId> = FxHashMap::default();
    // Globals: scalars whose address is never taken stay OIR globals; the rest are statics.
    let global_syms: FxHashMap<usize, usize> = ck
        .syms
        .iter()
        .enumerate()
        .filter_map(|(sid, s)| match s.kind {
            SymKind::Var { storage: Storage::Global(g), .. } => Some((g, sid)),
            _ => None,
        })
        .collect();
    let mut globals = Vec::with_capacity(ck.globals.len());
    for (gi, g) in ck.globals.iter().enumerate() {
        let taken = global_syms.get(&gi).is_some_and(|s| ck.addr_taken.contains(s));
        if !abi::is_aggregate(g.ty) && !taken {
            let ty = abi::scalar_ty(tt, g.ty);
            let init = match &g.init {
                Some(v) => const_bits(ty, v),
                None => 0,
            };
            m.globals.push(oir::Global { name: g.link_name.clone(), ty, init });
            globals.push(Var::Global(GlobalId(m.globals.len() as u32 - 1)));
        } else {
            let l = tt.layout(g.ty).expect("checked layout");
            let mut st =
                oir::Static { name: g.link_name.clone(), size: l.size.max(1) as u32, align: l.align.max(1) as u32, init: Vec::new(), relocs: Vec::new() };
            match &g.init {
                Some(ConstVal::Str(s)) if g.ty.core() == Core::String => {
                    let id = intern_str(&mut m, &mut strings, s);
                    st.init = vec![0; 16];
                    st.init[8..16].copy_from_slice(&(s.len() as u64).to_le_bytes());
                    st.relocs.push((0, AddrOf::Data(id, 0)));
                }
                Some(ConstVal::Str(s)) => {
                    let id = intern_str(&mut m, &mut strings, s);
                    st.init = vec![0; 8];
                    st.relocs.push((0, AddrOf::Data(id, 0)));
                }
                Some(v) => {
                    let ty = abi::scalar_ty(tt, g.ty);
                    st.init = const_bits(ty, v).to_le_bytes()[..ty.bytes() as usize].to_vec();
                }
                None => {}
            }
            m.statics.push(st);
            globals.push(Var::Static(StaticId(m.statics.len() as u32 - 1)));
        }
    }
    let mut helpers = Helpers::default();
    for (pid, p) in ck.procs.iter().enumerate() {
        let Some(di) = p.decl else { continue };
        let Decl::Proc { lit, .. } = &file.decls[di] else { unreachable!() };
        let linkage = if p.export { Linkage::Export } else { Linkage::Local };
        let lowered = p.abi.clone().expect("lowered signature");
        let b = FuncBuilder::new(p.link_name.clone(), lowered.sig.clone(), linkage);
        let mut l = Lower {
            f: file,
            ck,
            tt: &mut *tt,
            m: &mut m,
            callees: &callees,
            strings: &mut strings,
            helpers: &mut helpers,
            globals: &globals,
            nfuncs,
            b,
            vars: FxHashMap::default(),
            targets: Vec::new(),
            defers: Vec::new(),
            ctx: None,
            pid,
            lowered,
        };
        l.prologue();
        l.scoped(lit.body.as_ref().unwrap().stmts);
        if l.b.is_open() {
            // Falling off the end: a procedure without results, or with named results
            // (returns their values); the checker rejects a missing return otherwise.
            if p.results.is_empty() {
                l.b.terminate(Term::Ret(None));
            } else if !p.result_syms.is_empty() {
                l.finish_return(Vec::new());
            } else {
                l.b.terminate(Term::Unreachable);
            }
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
    let mut b = FuncBuilder::new(ENTRY.into(), Sig::simple(vec![], Some(AbiParam::new(Ty::I32)), CallConv::C), Linkage::Export);
    let null = b.ins(InstKind::Iconst { ty: Ty::Ptr, imm: 0 }, Ty::Ptr);
    b.call_func(odin_main, &[null], None);
    let zero = b.ins(InstKind::Iconst { ty: Ty::I32, imm: 0 }, Ty::I32);
    b.terminate(Term::Ret(Some(zero)));
    m.funcs.push(b.finish());
    if helpers.str_cmp {
        debug_assert_eq!(m.funcs.len() as u32, nfuncs + HELPER_STR_CMP);
        m.funcs.push(str_cmp_helper());
    }
    m
}

fn intern_str(m: &mut oir::Module, strings: &mut FxHashMap<Vec<u8>, DataId>, s: &[u8]) -> DataId {
    let mut bytes = s.to_vec();
    bytes.push(0);
    let next = strings.len();
    let id = *strings.entry(bytes.clone()).or_insert_with(|| DataId(next as u32));
    if id.index() == m.data.len() {
        m.data.push(oir::Data { name: format!("main.$str{}", id.0), bytes });
    }
    id
}

/// `vili.str_cmp(a, alen, b, blen) -> i64`: lexicographic unsigned byte comparison (-1, 0,
/// 1), as the official runtime's `string_cmp`.
fn str_cmp_helper() -> oir::Func {
    let p = AbiParam::new;
    let sig = Sig::simple(vec![p(Ty::Ptr), p(Ty::I64), p(Ty::Ptr), p(Ty::I64)], Some(p(Ty::I64)), CallConv::C);
    let mut b = FuncBuilder::new("vili.str_cmp".into(), sig, Linkage::Local);
    let i = b.new_local(Ty::I64);
    let n = b.new_local(Ty::I64);
    let get = |b: &mut FuncBuilder, l: u32, t| b.ins(InstKind::LocalGet(LocalId(l)), t);
    let zero = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 0 }, Ty::I64);
    b.ins_void(InstKind::LocalSet(i, zero));
    let (al, bl) = (get(&mut b, 1, Ty::I64), get(&mut b, 3, Ty::I64));
    let lt = b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: al, b: bl }, Ty::I8);
    let (tb, eb, head) = (b.new_block(), b.new_block(), b.new_block());
    b.terminate(Term::Br { cond: lt, then_: tb, else_: eb });
    b.switch_to(tb);
    let al = get(&mut b, 1, Ty::I64);
    b.ins_void(InstKind::LocalSet(n, al));
    b.terminate(Term::Jump(head));
    b.switch_to(eb);
    let bl = get(&mut b, 3, Ty::I64);
    b.ins_void(InstKind::LocalSet(n, bl));
    b.terminate(Term::Jump(head));
    let (body, tail, differ, next) = (b.new_block(), b.new_block(), b.new_block(), b.new_block());
    b.switch_to(head);
    let (iv, nv) = (b.ins(InstKind::LocalGet(i), Ty::I64), b.ins(InstKind::LocalGet(n), Ty::I64));
    let more = b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: iv, b: nv }, Ty::I8);
    b.terminate(Term::Br { cond: more, then_: body, else_: tail });
    let bytes = |b: &mut FuncBuilder| {
        let iv = b.ins(InstKind::LocalGet(i), Ty::I64);
        let (ap, bp) = (b.ins(InstKind::LocalGet(LocalId(0)), Ty::Ptr), b.ins(InstKind::LocalGet(LocalId(2)), Ty::Ptr));
        let pa = b.ins(InstKind::PtrAdd { ptr: ap, idx: Some(iv), scale: 1, off: 0 }, Ty::Ptr);
        let pb = b.ins(InstKind::PtrAdd { ptr: bp, idx: Some(iv), scale: 1, off: 0 }, Ty::Ptr);
        (b.ins(InstKind::Load { ty: Ty::I8, ptr: pa, off: 0 }, Ty::I8), b.ins(InstKind::Load { ty: Ty::I8, ptr: pb, off: 0 }, Ty::I8))
    };
    b.switch_to(body);
    let (ca, cb) = bytes(&mut b);
    let ne = b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::I8, a: ca, b: cb }, Ty::I8);
    b.terminate(Term::Br { cond: ne, then_: differ, else_: next });
    b.switch_to(next);
    let iv = b.ins(InstKind::LocalGet(i), Ty::I64);
    let one = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1 }, Ty::I64);
    let i1 = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: iv, b: one }, Ty::I64);
    b.ins_void(InstKind::LocalSet(i, i1));
    b.terminate(Term::Jump(head));
    // The bytes differ: -1 if a's byte is smaller (unsigned), else 1.
    b.switch_to(differ);
    let (ca, cb) = bytes(&mut b);
    let lt = b.ins(InstKind::Icmp { cc: IntCC::Ult, ty: Ty::I8, a: ca, b: cb }, Ty::I8);
    let w = b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: lt }, Ty::I64);
    let two = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 2 }, Ty::I64);
    let m = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: w, b: two }, Ty::I64);
    let one = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1 }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: one, b: m }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    // Common prefix: compare the lengths.
    b.switch_to(tail);
    let (al, bl) = (get(&mut b, 1, Ty::I64), get(&mut b, 3, Ty::I64));
    let lt = b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: al, b: bl }, Ty::I8);
    let gt = b.ins(InstKind::Icmp { cc: IntCC::Sgt, ty: Ty::I64, a: al, b: bl }, Ty::I8);
    let lt64 = b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: lt }, Ty::I64);
    let gt64 = b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: gt }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: gt64, b: lt64 }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    b.finish()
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
    label: Option<Sym>,
    brk: BlockId,
    cont: Option<BlockId>,
    /// False for labeled `if`/blocks, which only `break label` can target.
    unlabeled: bool,
    /// Number of defer scopes open outside the target (those stay when jumping to it).
    defer_depth: usize,
}

struct Lower<'a> {
    f: &'a File,
    ck: &'a Checked,
    tt: &'a mut TypeTable,
    m: &'a mut oir::Module,
    callees: &'a [Callee],
    strings: &'a mut FxHashMap<Vec<u8>, DataId>,
    helpers: &'a mut Helpers,
    globals: &'a [Var],
    nfuncs: u32,
    b: FuncBuilder,
    vars: FxHashMap<usize, Var>,
    targets: Vec<Target>,
    /// Deferred statements of each open scope (innermost last).
    defers: Vec<Vec<StmtId>>,
    ctx: Option<LocalId>,
    pid: usize,
    lowered: abi::Lowered,
}

fn strip<'f>(f: &'f File, e: &'f Expr) -> &'f Expr {
    match e.kind {
        ExprKind::Paren(x) => strip(f, f.expr(x)),
        _ => e,
    }
}

impl<'a> Lower<'a> {
    fn ex(&self, id: ExprId) -> &'a Expr {
        let f: &'a File = self.f;
        f.expr(id)
    }
    fn st(&self, id: StmtId) -> &'a Stmt {
        let f: &'a File = self.f;
        f.stmt(id)
    }
    fn ls<T: ListItem>(&self, l: List<T>) -> &'a [T] {
        let f: &'a File = self.f;
        f.list(l)
    }
    fn exprs(&self, l: ExprList) -> Vec<&'a Expr> {
        self.ls(l).iter().map(|&e| self.ex(e)).collect()
    }
    fn strip(&self, e: &'a Expr) -> &'a Expr {
        let f: &'a File = self.f;
        strip(f, e)
    }

    fn ty(&self, e: &Expr) -> TypeId {
        self.ck.types[e.id.index()]
    }

    // ------------------------------------------------------------- types

    fn agg(&self, t: TypeId) -> bool {
        abi::is_aggregate(t)
    }
    /// The OIR type of a scalar type.
    fn sty(&mut self, t: TypeId) -> Ty {
        abi::scalar_ty(self.tt, t)
    }
    fn size(&mut self, t: TypeId) -> u32 {
        self.tt.size_of(t).expect("checked layout") as u32
    }
    fn align(&mut self, t: TypeId) -> u32 {
        self.tt.align_of(t).expect("checked layout").max(1) as u32
    }
    fn base_kind(&self, t: TypeId) -> Option<TypeKind> {
        if t.is_predeclared() {
            return None;
        }
        let b = self.tt.base(t)?;
        match self.tt.kind(b) {
            TypeKind::Predeclared => None,
            k => Some(k.clone()),
        }
    }
    /// The type used for arithmetic, comparison and conversion of a scalar: an enum's
    /// base integer, a bit_set's unsigned integer of its size, otherwise the type itself.
    fn mt(&mut self, t: TypeId) -> TypeId {
        match t.core() {
            Core::Enum => match self.base_kind(t) {
                Some(TypeKind::Enum(e)) => e.base,
                _ => unreachable!(),
            },
            Core::BitSet => match self.sty(t) {
                Ty::I8 => TypeId::int(IntTy::U8),
                Ty::I16 => TypeId::int(IntTy::U16),
                Ty::I32 => TypeId::int(IntTy::U32),
                _ => TypeId::int(IntTy::U64),
            },
            _ if t.is_untyped() && t != TypeId::UNTYPED_NIL && t != TypeId::UNTYPED_STRING => t.default_type(),
            _ => t,
        }
    }

    // ------------------------------------------------------------- small helpers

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

    fn zero(&mut self, ty: Ty) -> ValueId {
        if ty.is_float() { self.b.ins(InstKind::Fconst { ty, value: 0.0 }, ty) } else { self.iconst(ty, 0) }
    }

    /// A fresh stack slot of `size` bytes, padded to a multiple of 8 so the ABI's
    /// register-sized parts can be read and written whole.
    fn raw_temp(&mut self, size: u32, align: u32) -> SlotId {
        self.b.new_slot(size.max(1).next_multiple_of(8), align.clamp(1, 16))
    }
    fn temp(&mut self, t: TypeId) -> SlotId {
        let (size, align) = (self.size(t), self.align(t));
        self.raw_temp(size, align)
    }
    fn slot_addr(&mut self, s: SlotId) -> ValueId {
        self.b.ins(InstKind::SlotAddr(s), Ty::Ptr)
    }
    fn ptr_add(&mut self, p: ValueId, off: u32) -> ValueId {
        if off == 0 {
            return p;
        }
        self.b.ins(InstKind::PtrAdd { ptr: p, idx: None, scale: 1, off: off as i32 }, Ty::Ptr)
    }
    fn load(&mut self, ty: Ty, p: ValueId, off: u32) -> ValueId {
        self.b.ins(InstKind::Load { ty, ptr: p, off: off as i32 }, ty)
    }
    fn store_at(&mut self, ty: Ty, p: ValueId, off: u32, val: ValueId) {
        self.b.ins_void(InstKind::Store { ty, ptr: p, off: off as i32, val });
    }
    fn copy(&mut self, dst: ValueId, src: ValueId, size: u32) {
        if size > 0 {
            self.b.ins_void(InstKind::MemCopy { dst, src, size });
        }
    }
    fn memzero(&mut self, dst: ValueId, size: u32) {
        if size > 0 {
            self.b.ins_void(InstKind::MemZero { dst, size });
        }
    }
    fn local_get(&mut self, l: LocalId, ty: Ty) -> ValueId {
        self.b.ins(InstKind::LocalGet(l), ty)
    }
    fn local_of(&mut self, v: ValueId) -> LocalId {
        let ty = self.b.func.value_types[v.index()];
        let l = self.b.new_local(ty);
        self.b.ins_void(InstKind::LocalSet(l, v));
        l
    }
    /// An integer of any width as an `I64` (sign- or zero-extended by its type).
    fn widen_i64(&mut self, t: TypeId, v: ValueId) -> ValueId {
        let t = self.mt(t);
        self.convert(t, TypeId::int(IntTy::Int), v)
    }

    /// The zero value of `t`.
    fn zero_value(&mut self, t: TypeId) -> V {
        if self.agg(t) {
            let s = self.temp(t);
            let p = self.slot_addr(s);
            let size = self.size(t);
            self.memzero(p, size);
            V::M(p)
        } else {
            let ty = self.sty(t);
            V::S(self.zero(ty))
        }
    }

    /// The memory of an aggregate value, or a scalar stored to a fresh temporary.
    fn mem_of(&mut self, v: V, t: TypeId) -> ValueId {
        match v {
            V::M(p) => p,
            V::S(x) => {
                let s = self.temp(t);
                let p = self.slot_addr(s);
                let ty = self.sty(t);
                self.store_at(ty, p, 0, x);
                p
            }
        }
    }

    fn scalar(v: V) -> ValueId {
        match v {
            V::S(x) => x,
            V::M(_) => unreachable!("aggregate used as a scalar"),
        }
    }

    /// Keep values across blocks.
    fn keep(&mut self, vs: &[(V, TypeId)]) -> Vec<Kept> {
        vs.iter()
            .map(|&(v, t)| match v {
                V::S(x) => {
                    let ty = self.b.func.value_types[x.index()];
                    Kept::Reg(self.local_of(x), ty)
                }
                V::M(p) => {
                    let s = self.temp(t);
                    let d = self.slot_addr(s);
                    let size = self.size(t);
                    self.copy(d, p, size);
                    Kept::Mem(s)
                }
            })
            .collect()
    }

    fn restore(&mut self, k: Kept) -> V {
        match k {
            Kept::Reg(l, ty) => V::S(self.local_get(l, ty)),
            Kept::Mem(s) => V::M(self.slot_addr(s)),
        }
    }

    // ------------------------------------------------------------- constants

    fn str_data(&mut self, s: &[u8]) -> ValueId {
        let id = intern_str(self.m, self.strings, s);
        self.b.ins(InstKind::DataAddr(id), Ty::Ptr)
    }

    /// A `string` value {data, len} in a fresh temporary.
    fn make_string(&mut self, data: ValueId, len: ValueId) -> V {
        let s = self.temp(TypeId::STRING);
        let p = self.slot_addr(s);
        self.store_at(Ty::Ptr, p, 0, data);
        self.store_at(Ty::I64, p, 8, len);
        V::M(p)
    }

    fn constant(&mut self, t: TypeId, v: &ConstVal) -> V {
        let t = if t.is_untyped() && t != TypeId::UNTYPED_STRING { t.default_type() } else { t };
        match v {
            ConstVal::Str(s) if t.core() == Core::String || t == TypeId::UNTYPED_STRING => {
                let data = self.str_data(s);
                let len = self.iconst(Ty::I64, s.len() as u64);
                self.make_string(data, len)
            }
            ConstVal::Str(s) => V::S(self.str_data(s)),
            ConstVal::Float(f) => {
                let ty = self.sty(t);
                if ty.is_float() {
                    V::S(self.b.ins(InstKind::Fconst { ty, value: f.to_f64() }, ty))
                } else {
                    // A float constant converted to an integer type (checked integral).
                    let i = f.as_integer().and_then(|i| i.to_i128()).expect("integral constant");
                    V::S(self.iconst(ty, i as u64))
                }
            }
            ConstVal::Int(i) if t.is_float() => {
                let ty = self.sty(t);
                V::S(self.b.ins(InstKind::Fconst { ty, value: i.to_f64() }, ty))
            }
            _ => {
                let ty = self.sty(t);
                let bits = const_bits(ty, v);
                V::S(self.iconst(ty, bits))
            }
        }
    }

    // ------------------------------------------------------------- variables

    fn new_var(&mut self, sid: usize, t: TypeId) -> Var {
        let v = if self.agg(t) || self.ck.addr_taken.contains(&sid) {
            Var::Slot(self.temp(t))
        } else {
            let ty = self.sty(t);
            Var::Reg(self.b.new_local(ty))
        };
        self.vars.insert(sid, v);
        v
    }

    /// The symbol a declared name introduces (None for `_` and names without one).
    fn decl_sym(&self, name: &Name) -> Option<(usize, TypeId)> {
        if self.f.name(name) == "_" {
            return None;
        }
        let sid = *self.ck.decl_syms.get(&name.span.lo)?;
        match &self.ck.syms[sid].kind {
            SymKind::Var { ty, storage: Storage::Local, .. } => Some((sid, *ty)),
            _ => None,
        }
    }

    /// Declare the variable a name introduces.
    fn sym_var(&mut self, name: &Name) -> Option<(Var, TypeId)> {
        let (sid, ty) = self.decl_sym(name)?;
        Some((self.new_var(sid, ty), ty))
    }

    fn var_of(&self, sid: usize) -> Var {
        match &self.ck.syms[sid].kind {
            SymKind::Var { storage: Storage::Global(g), .. } => self.globals[*g],
            _ => *self.vars.get(&sid).expect("variable declared before use"),
        }
    }

    fn var_addr(&mut self, v: Var) -> ValueId {
        match v {
            Var::Slot(s) => self.slot_addr(s),
            Var::Ind(l) => self.local_get(l, Ty::Ptr),
            Var::Static(s) => self.b.ins(InstKind::StaticAddr(s), Ty::Ptr),
            Var::Reg(_) | Var::Global(_) => unreachable!("scalar register variable has no address"),
        }
    }

    fn load_place(&mut self, p: Place, t: TypeId) -> V {
        match p {
            Place::Var(Var::Reg(l)) => {
                let ty = self.sty(t);
                V::S(self.local_get(l, ty))
            }
            Place::Var(Var::Global(g)) => {
                let ty = self.sty(t);
                V::S(self.b.ins(InstKind::GlobalGet(g), ty))
            }
            Place::Var(v) => {
                let a = self.var_addr(v);
                self.load_mem(a, t)
            }
            Place::Mem(a) => self.load_mem(a, t),
            Place::Discard => unreachable!("load from `_`"),
        }
    }

    fn load_mem(&mut self, a: ValueId, t: TypeId) -> V {
        if self.agg(t) {
            V::M(a)
        } else {
            let ty = self.sty(t);
            V::S(self.load(ty, a, 0))
        }
    }

    fn store_place(&mut self, p: Place, t: TypeId, v: V) {
        match p {
            Place::Discard => {}
            Place::Var(Var::Reg(l)) => self.b.ins_void(InstKind::LocalSet(l, Self::scalar(v))),
            Place::Var(Var::Global(g)) => self.b.ins_void(InstKind::GlobalSet(g, Self::scalar(v))),
            Place::Var(var) => {
                let a = self.var_addr(var);
                self.store_mem(a, t, v);
            }
            Place::Mem(a) => self.store_mem(a, t, v),
        }
    }

    /// Zero-initialize a variable. An aggregate (or any variable in memory) is zeroed in
    /// place: building the zero value in a temporary and copying it would double the
    /// frame (M3B fix).
    fn zero_var(&mut self, var: Var, t: TypeId) {
        match var {
            Var::Reg(_) | Var::Global(_) => {
                let z = self.zero_value(t);
                self.store_place(Place::Var(var), t, z);
            }
            _ if self.agg(t) => {
                let a = self.var_addr(var);
                let size = self.size(t);
                self.memzero(a, size);
            }
            _ => {
                let z = self.zero_value(t);
                self.store_place(Place::Var(var), t, z);
            }
        }
    }

    fn store_mem(&mut self, a: ValueId, t: TypeId, v: V) {
        match v {
            V::M(src) => {
                let size = self.size(t);
                self.copy(a, src, size);
            }
            V::S(x) => {
                let ty = self.sty(t);
                self.store_at(ty, a, 0, x);
            }
        }
    }

    // ------------------------------------------------------------- prologue / ABI

    fn prologue(&mut self) {
        let p = &self.ck.procs[self.pid];
        let (params, syms, results, rsyms) = (p.params.clone(), p.param_syms.clone(), p.results.clone(), p.result_syms.clone());
        self.ctx = self.lowered.ctx.map(LocalId);
        for (k, (&t, &sid)) in params.iter().zip(&syms).enumerate() {
            let (pass, first) = self.lowered.params[k].clone();
            let var = match pass {
                Pass::Scalar(_) if !self.ck.addr_taken.contains(&sid) => Var::Reg(LocalId(first)),
                Pass::Scalar(a) => {
                    let s = self.temp(t);
                    let ptr = self.slot_addr(s);
                    let v = self.local_get(LocalId(first), a.ty);
                    self.store_at(a.ty, ptr, 0, v);
                    Var::Slot(s)
                }
                Pass::Parts(parts) => {
                    let s = self.temp_parts(t, &parts);
                    let ptr = self.slot_addr(s);
                    for (i, part) in parts.iter().enumerate() {
                        let v = self.local_get(LocalId(first + i as u32), part.ty);
                        self.store_at(part.ty, ptr, part.off, v);
                    }
                    Var::Slot(s)
                }
                Pass::Indirect => Var::Ind(LocalId(first)),
                Pass::Ignore => Var::Slot(self.temp(t)),
            };
            self.vars.insert(sid, var);
        }
        for (&t, &sid) in results.iter().zip(&rsyms) {
            let v = self.new_var(sid, t);
            let z = self.zero_value(t);
            self.store_place(Place::Var(v), t, z);
        }
    }

    /// A temporary able to hold `t` and every ABI part at its offset.
    fn temp_parts(&mut self, t: TypeId, parts: &[Part]) -> SlotId {
        let size = self.size(t);
        let need = parts.iter().map(|p| p.off + p.ty.bytes()).max().unwrap_or(0).max(size);
        let align = self.align(t).max(parts.iter().map(|p| p.ty.bytes()).max().unwrap_or(1));
        self.raw_temp(need, align)
    }

    /// Read the ABI parts of the value at `ptr` (via a padded copy when a part would read
    /// past the value).
    fn load_parts(&mut self, ptr: ValueId, t: TypeId, parts: &[Part]) -> Vec<ValueId> {
        let size = self.size(t);
        let src = if parts.iter().any(|p| p.off + p.ty.bytes() > size) {
            // The bytes past the value are defined as zero (never read uninitialized).
            let s = self.temp_parts(t, parts);
            let d = self.slot_addr(s);
            let need = parts.iter().map(|p| p.off + p.ty.bytes()).max().unwrap_or(0);
            self.memzero(d, need);
            self.copy(d, ptr, size);
            d
        } else {
            ptr
        };
        parts.iter().map(|p| self.load(p.ty, src, p.off)).collect()
    }

    /// The machine values of one result `v` of type `t` passed as `rp`.
    fn ret_values(&mut self, v: V, t: TypeId, rp: &RetPass) -> Vec<ValueId> {
        match rp {
            RetPass::Void => Vec::new(),
            RetPass::Scalar(_) => vec![Self::scalar(v)],
            RetPass::Parts(parts) => {
                let p = self.mem_of(v, t);
                self.load_parts(p, t, parts)
            }
            RetPass::Sret => {
                let dst = self.local_get(LocalId(0), Ty::Ptr);
                let src = self.mem_of(v, t);
                let size = self.size(t);
                self.copy(dst, src, size);
                Vec::new()
            }
        }
    }

    fn emit_ret(&mut self, vals: Vec<ValueId>) {
        match vals.len() {
            0 => self.b.terminate(Term::Ret(None)),
            1 => self.b.terminate(Term::Ret(Some(vals[0]))),
            _ => self.b.ret_n(&vals),
        }
    }

    /// Store the result values where the convention wants them; returns the register
    /// values to return (computed before the defers run).
    fn result_values(&mut self, vs: &[V]) -> Vec<ValueId> {
        let results = self.ck.procs[self.pid].results.clone();
        match self.lowered.results.clone() {
            Results::Single(rp) => match vs.first() {
                Some(&v) => self.ret_values(v, results[0], &rp),
                None => Vec::new(),
            },
            Results::Tuple { tuple, offsets, ret } => {
                // Zeroed first: the padding between results is read with the registers.
                let s = self.temp(tuple);
                let p = self.slot_addr(s);
                let size = self.size(tuple);
                self.memzero(p, size);
                for ((&v, &t), &off) in vs.iter().zip(&results).zip(&offsets) {
                    let dst = self.ptr_add(p, off);
                    self.store_mem(dst, t, v);
                }
                self.ret_values(V::M(p), tuple, &ret)
            }
            Results::Split { out, last } => {
                let n = results.len();
                for i in 0..n - 1 {
                    let dst = self.local_get(LocalId(out[i]), Ty::Ptr);
                    self.store_mem(dst, results[i], vs[i]);
                }
                self.ret_values(vs[n - 1], results[n - 1], &last)
            }
        }
    }

    /// `return vs` (empty: a bare return of the named results).
    fn finish_return(&mut self, vals: Vec<V>) {
        let p = &self.ck.procs[self.pid];
        let (results, rsyms) = (p.results.clone(), p.result_syms.clone());
        let vals: Vec<V> = if vals.is_empty() && !results.is_empty() {
            rsyms.iter().zip(&results).map(|(&s, &t)| self.load_place(Place::Var(self.var_of(s)), t)).collect()
        } else {
            vals
        };
        let has_defers = self.defers.iter().any(|d| !d.is_empty());
        if !has_defers {
            let regs = self.result_values(&vals);
            self.emit_ret(regs);
            return;
        }
        // Snapshot the values, store them into the named results and the result
        // locations, run the defers, then return the snapshot.
        let pairs: Vec<(V, TypeId)> = vals.iter().copied().zip(results.iter().copied()).collect();
        let kept = self.keep(&pairs);
        if !rsyms.is_empty() {
            for (i, (&s, &t)) in rsyms.iter().zip(&results).enumerate() {
                let v = self.restore(kept[i]);
                let pl = Place::Var(self.var_of(s));
                self.store_place(pl, t, v);
            }
        }
        let vals: Vec<V> = kept.iter().map(|&k| self.restore(k)).collect();
        let regs = self.result_values(&vals);
        let regs_l: Vec<LocalId> = regs.iter().map(|&r| self.local_of(r)).collect();
        self.run_defers(0);
        self.ensure_open();
        let regs: Vec<ValueId> = regs_l
            .iter()
            .map(|&l| {
                let ty = self.b.func.locals[l.index()];
                self.local_get(l, ty)
            })
            .collect();
        self.emit_ret(regs);
    }

    // ------------------------------------------------------------- statements

    /// A block scope: its deferred statements run when control leaves it normally.
    fn scoped(&mut self, stmts: StmtList) {
        self.defers.push(Vec::new());
        for &s in self.ls(stmts) {
            self.stmt(self.st(s));
        }
        self.close_scope();
    }

    /// Close the innermost scope, running its deferred statements (last first) when
    /// control reaches its end.
    fn close_scope(&mut self) {
        let ds = self.defers.pop().unwrap();
        if self.b.is_open() {
            for &d in ds.iter().rev() {
                self.defers.push(Vec::new());
                self.stmt(self.st(d));
                self.close_scope();
            }
        }
    }

    /// Run the deferred statements of the scopes at index `depth` and above (innermost
    /// first), for a `return`, `break` or `continue` leaving them. The scopes stay open.
    fn run_defers(&mut self, depth: usize) {
        let saved = std::mem::take(&mut self.defers);
        for (i, scope) in saved.iter().enumerate().skip(depth).rev() {
            self.defers = saved[..i].to_vec();
            for &d in scope.iter().rev() {
                self.ensure_open();
                self.defers.push(Vec::new());
                self.stmt(self.st(d));
                self.close_scope();
            }
        }
        self.defers = saved;
    }

    fn stmt(&mut self, s: &'a Stmt) {
        self.ensure_open();
        match s.kind {
            StmtKind::Expr(e) => {
                let e = self.strip(self.ex(e));
                if let ExprKind::Call { .. } = e.kind
                    && let Some(CallTarget::Proc(_)) = self.ck.call(e.id)
                {
                    self.call_expr(e);
                } else {
                    self.val_any(e);
                }
            }
            StmtKind::Const { .. } => {}
            StmtKind::Var { names, values, .. } => {
                let names = self.ls(names);
                let refs = self.exprs(values);
                if refs.len() == 1 && names.len() > 1 {
                    let vs = self.multi(refs[0]);
                    for (n, (v, t)) in names.iter().zip(vs) {
                        if let Some((var, vt)) = self.sym_var(n) {
                            let v = self.coerce(v, t, vt);
                            self.store_place(Place::Var(var), vt, v);
                        }
                    }
                    return;
                }
                if refs.is_empty() || refs.iter().all(|e| matches!(e.kind, ExprKind::Uninit)) {
                    for n in names {
                        if let Some((var, t)) = self.sym_var(n) {
                            self.zero_var(var, t);
                        }
                    }
                    return;
                }
                // All values are evaluated before any variable is initialised.
                let tys: Vec<TypeId> = names.iter().zip(&refs).map(|(n, r)| self.decl_sym(n).map_or_else(|| self.ty(r), |x| x.1)).collect();
                let vals = self.vals_list(&refs, Some(&tys));
                for ((n, v), &t) in names.iter().zip(vals).zip(&tys) {
                    if let Some((var, _)) = self.sym_var(n) {
                        self.store_place(Place::Var(var), t, v);
                    }
                }
            }
            StmtKind::Assign { lhs, op: None, rhs, .. } => {
                let lhs = self.exprs(lhs);
                let refs = self.exprs(rhs);
                if refs.len() == 1 && lhs.len() > 1 {
                    let vs = self.multi(refs[0]);
                    let kept = self.keep(&vs);
                    for ((l, (_, t)), k) in lhs.into_iter().zip(vs).zip(kept) {
                        let lt = self.ty(l);
                        let v = self.restore(k);
                        let v = self.coerce(v, t, lt);
                        let p = self.place(l);
                        self.store_place(p, lt, v);
                    }
                    return;
                }
                let tys: Vec<TypeId> = lhs.iter().zip(&refs).map(|(l, r)| if self.is_discard(l) { self.ty(r) } else { self.ty(l) }).collect();
                let vals = self.vals_list(&refs, Some(&tys));
                if lhs.len() == 1 {
                    let p = self.place(lhs[0]);
                    self.store_place(p, tys[0], vals[0]);
                    return;
                }
                // Parallel assignment: every value is read before any store.
                let pairs: Vec<(V, TypeId)> = vals.into_iter().zip(tys.iter().copied()).collect();
                let kept = self.keep(&pairs);
                for ((l, k), &t) in lhs.into_iter().zip(kept).zip(&tys) {
                    let v = self.restore(k);
                    let p = self.place(l);
                    self.store_place(p, t, v);
                }
            }
            StmtKind::Assign { lhs, op: Some(op), rhs, .. } => {
                let target = self.ex(self.ls(lhs)[0]);
                let rhs0 = self.ex(self.ls(rhs)[0]);
                let t = self.ty(target);
                // Upstream evaluates the right-hand side before loading the target
                // (`g += f()` sees f's write to g).
                let rt = self.ty(rhs0);
                let b = self.expr(rhs0);
                let b = if self.has_cf(target) {
                    let l = self.local_of(b);
                    let p = self.place(target);
                    let ty = self.b.func.locals[l.index()];
                    let b = self.local_get(l, ty);
                    let a = Self::scalar(self.load_place(p, t));
                    let v = self.arith_any(op, t, rt, a, b);
                    self.store_place(p, t, V::S(v));
                    return;
                } else {
                    b
                };
                let p = self.place(target);
                let a = Self::scalar(self.load_place(p, t));
                let v = self.arith_any(op, t, rt, a, b);
                self.store_place(p, t, V::S(v));
            }
            StmtKind::If { init, cond, then_, else_ } => {
                self.defers.push(Vec::new());
                if let Some(i) = init {
                    self.stmt(self.st(i));
                }
                let then_b = self.b.new_block();
                let else_b = self.b.new_block();
                let done = self.b.new_block();
                self.branch(self.ex(cond), then_b, else_b);
                self.b.switch_to(then_b);
                self.scoped(then_.stmts);
                self.jump(done);
                self.b.switch_to(else_b);
                if let Some(e) = else_ {
                    self.stmt(self.st(e));
                }
                self.jump(done);
                self.b.switch_to(done);
                self.close_scope();
            }
            StmtKind::For { label, init, cond, post, body } => {
                self.defers.push(Vec::new());
                if let Some(i) = init {
                    self.stmt(self.st(i));
                }
                let head = self.b.new_block();
                let body_b = self.b.new_block();
                let post_b = self.b.new_block();
                let done = self.b.new_block();
                self.jump(head);
                self.b.switch_to(head);
                match cond {
                    Some(c) => self.branch(self.ex(c), body_b, done),
                    None => self.b.terminate(Term::Jump(body_b)),
                }
                self.b.switch_to(body_b);
                let depth = self.defers.len();
                self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(post_b), unlabeled: true, defer_depth: depth });
                self.scoped(body.stmts);
                self.targets.pop();
                self.jump(post_b);
                self.b.switch_to(post_b);
                if let Some(p) = post {
                    self.stmt(self.st(p));
                }
                self.jump(head);
                self.b.switch_to(done);
                self.close_scope();
            }
            StmtKind::ForRange { label, var, lo, hi, inclusive, body } => self.range_loop(label, var, self.ex(lo), self.ex(hi), inclusive, body),
            StmtKind::ForIn { label, vals, by_ref, x, body } => self.for_in(label, self.ls(vals), by_ref, self.ex(x), body),
            StmtKind::Switch { label, init, tag, clauses, .. } => {
                self.defers.push(Vec::new());
                if let Some(i) = init {
                    self.stmt(self.st(i));
                }
                self.switch(label, tag.map(|t| self.ex(t)), self.ls(clauses));
                self.close_scope();
            }
            StmtKind::TypeSwitch { label, by_ref, x, clauses, .. } => self.type_switch(label, by_ref, self.ex(x), self.ls(clauses)),
            StmtKind::Defer(d) => {
                self.defers.last_mut().expect("defer inside a scope").push(d);
            }
            StmtKind::Return(vs) => {
                let es = self.exprs(vs);
                let results = self.ck.procs[self.pid].results.clone();
                let vals: Vec<V> = if es.is_empty() {
                    Vec::new()
                } else if es.len() == 1 && results.len() > 1 {
                    let vs = self.multi(es[0]);
                    vs.into_iter().zip(&results).map(|((v, t), &rt)| self.coerce(v, t, rt)).collect()
                } else {
                    self.vals_list(&es, Some(&results))
                };
                self.finish_return(vals);
            }
            StmtKind::Break(label) | StmtKind::Continue(label) => {
                let is_break = matches!(s.kind, StmtKind::Break(_));
                let t = self
                    .targets
                    .iter()
                    .rev()
                    .find(|t| match label {
                        Some(l) => t.label == Some(l.sym),
                        None => t.unlabeled && (is_break || t.cont.is_some()),
                    })
                    .expect("checked branch target");
                let to = if is_break { t.brk } else { t.cont.unwrap() };
                let depth = t.defer_depth;
                self.run_defers(depth);
                self.ensure_open();
                self.b.terminate(Term::Jump(to));
            }
            StmtKind::Fallthrough => unreachable!("fallthrough is handled by the switch lowering"),
            StmtKind::Block(b) => self.scoped(b.stmts),
            StmtKind::Labeled { label, stmt } => {
                let done = self.b.new_block();
                let depth = self.defers.len();
                self.targets.push(Target { label: Some(label.sym), brk: done, cont: None, unlabeled: false, defer_depth: depth });
                self.stmt(self.st(stmt));
                self.targets.pop();
                self.jump(done);
                self.b.switch_to(done);
            }
        }
    }

    fn is_discard(&self, e: &Expr) -> bool {
        matches!(self.strip_ref(e).kind, ExprKind::Ident(_)) && self.ck.ident(self.strip_ref(e).id).is_none()
    }
    fn strip_ref<'e>(&self, e: &'e Expr) -> &'e Expr
    where
        'a: 'e,
    {
        match e.kind {
            ExprKind::Paren(x) => self.strip_ref(self.ex(x)),
            _ => e,
        }
    }

    /// Mirrors the official `lb_build_range_interval`.
    fn range_loop(&mut self, label: Option<Name>, var: Option<Name>, lo: &'a Expr, hi: &'a Expr, inclusive: bool, body: Block) {
        let t = self.ty(lo);
        let mt = self.mt(t);
        let ty = self.sty(t);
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
        let cur = self.local_get(value, ty);
        let cc = match (inclusive, mt.signed()) {
            (false, true) => IntCC::Slt,
            (false, false) => IntCC::Ult,
            (true, true) => IntCC::Sle,
            (true, false) => IntCC::Ule,
        };
        let c = self.b.ins(InstKind::Icmp { cc, ty, a: cur, b: up }, Ty::I8);
        self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        self.b.switch_to(body_b);
        self.defers.push(Vec::new());
        if let Some(v) = var
            && let Some((var, vt)) = self.sym_var(&v)
        {
            let cur = self.local_get(value, ty);
            self.store_place(Place::Var(var), vt, V::S(cur));
        }
        let cont = if inclusive { check } else { post };
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(cont), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(cont);
        // `..=`: stop when the value reached the bound, so the increment cannot wrap.
        self.b.switch_to(check);
        if inclusive {
            let cur = self.local_get(value, ty);
            let up = self.local_get(upper, ty);
            let ne = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a: cur, b: up }, Ty::I8);
            self.b.terminate(Term::Br { cond: ne, then_: post, else_: done });
        } else {
            self.b.terminate(Term::Unreachable);
        }
        self.b.switch_to(post);
        let cur = self.local_get(value, ty);
        let one = self.iconst(ty, 1);
        let next = self.b.ins(InstKind::Bin { op: BinOp::Add, ty, a: cur, b: one }, ty);
        self.b.ins_void(InstKind::LocalSet(value, next));
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(done);
    }

    /// `for v, i in x` over an array or a slice (`x` evaluated once; the official
    /// `lb_build_range_indexed`).
    fn for_in(&mut self, label: Option<Name>, names: &'a [Name], by_ref: bool, x: &'a Expr, body: Block) {
        let xt = self.ty(x);
        // A pointer to an array or a slice is iterated through.
        let (xt, via_ptr) = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) => (inner, true),
            _ => (xt, false),
        };
        let (elem, len_const) = match self.base_kind(xt) {
            Some(TypeKind::Array { elem, len }) => (elem, Some(len)),
            Some(TypeKind::Slice(elem)) => (elem, None),
            _ => unreachable!("checked for-in operand"),
        };
        let esize = self.size(elem);
        let xp = if via_ptr {
            self.expr(x)
        } else {
            let xv = self.val(x);
            self.mem_of(xv, xt)
        };
        let (base, n) = match len_const {
            Some(n) => (xp, self.iconst(Ty::I64, n)),
            None => (self.load(Ty::Ptr, xp, 0), self.load(Ty::I64, xp, 8)),
        };
        let base_l = self.local_of(base);
        let len_l = self.local_of(n);
        let z = self.iconst(Ty::I64, 0);
        let idx = self.local_of(z);
        let head = self.b.new_block();
        let body_b = self.b.new_block();
        let post = self.b.new_block();
        let done = self.b.new_block();
        self.jump(head);
        self.b.switch_to(head);
        let i = self.local_get(idx, Ty::I64);
        let n = self.local_get(len_l, Ty::I64);
        let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: i, b: n }, Ty::I8);
        self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        self.b.switch_to(body_b);
        self.defers.push(Vec::new());
        let i = self.local_get(idx, Ty::I64);
        let base = self.local_get(base_l, Ty::Ptr);
        let ep = self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(i), scale: esize, off: 0 }, Ty::Ptr);
        if let Some(n0) = names.first()
            && let Some((sid, _)) = self.decl_sym(n0)
        {
            if by_ref {
                let l = self.local_of(ep);
                self.vars.insert(sid, Var::Ind(l));
            } else {
                let var = self.new_var(sid, elem);
                let v = self.load_mem(ep, elem);
                self.store_place(Place::Var(var), elem, v);
            }
        }
        if let Some(n1) = names.get(1)
            && let Some((var, _)) = self.sym_var(n1)
        {
            let i = self.local_get(idx, Ty::I64);
            self.store_place(Place::Var(var), TypeId::int(IntTy::Int), V::S(i));
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(post), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(post);
        self.b.switch_to(post);
        let i = self.local_get(idx, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let i1 = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: i, b: one }, Ty::I64);
        self.b.ins_void(InstKind::LocalSet(idx, i1));
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(done);
    }

    fn switch(&mut self, label: Option<Name>, tag: Option<&'a Expr>, clauses: &'a [CaseClause]) {
        let tag_info = tag.map(|t| {
            let ty = self.ty(t);
            let v = self.val(t);
            (ty, self.keep(&[(v, ty)])[0])
        });
        let bodies: Vec<BlockId> = clauses.iter().map(|_| self.b.new_block()).collect();
        let done = self.b.new_block();
        let default = clauses.iter().position(|c| c.items.is_empty());
        for (ci, cl) in clauses.iter().enumerate() {
            for &item in self.ls(cl.items) {
                let next = self.b.new_block();
                let cond = match (item, tag_info) {
                    (CaseItem::Single(e), None) => self.expr(self.ex(e)),
                    (CaseItem::Single(e), Some((t, kept))) => {
                        let v = self.val_as(self.ex(e), t);
                        let tv = self.restore(kept);
                        self.compare_v(BinaryOp::Eq, t, tv, v)
                    }
                    (CaseItem::Range { lo, hi, inclusive }, Some((t, kept))) => {
                        // lo <= tag && tag < hi (or <= hi); both bounds are evaluated.
                        let bounds = self.eval_list(&[self.ex(lo), self.ex(hi)]);
                        let tv = Self::scalar(self.restore(kept));
                        let mt = self.mt(t);
                        let c1 = self.compare(BinaryOp::LtEq, mt, bounds[0], tv);
                        let c2 = self.compare(if inclusive { BinaryOp::LtEq } else { BinaryOp::Lt }, mt, tv, bounds[1]);
                        self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: c1, b: c2 }, Ty::I8)
                    }
                    (CaseItem::Range { .. }, None) => unreachable!("checked"),
                };
                self.b.terminate(Term::Br { cond, then_: bodies[ci], else_: next });
                self.b.switch_to(next);
            }
        }
        self.jump(default.map_or(done, |d| bodies[d]));
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: None, unlabeled: true, defer_depth: depth });
        for (ci, cl) in clauses.iter().enumerate() {
            self.b.switch_to(bodies[ci]);
            let body = self.ls(cl.body);
            let falls = matches!(body.last().map(|&s| self.st(s).kind), Some(StmtKind::Fallthrough));
            let n = if falls { body.len() - 1 } else { body.len() };
            self.defers.push(Vec::new());
            for &st in &body[..n] {
                self.stmt(self.st(st));
            }
            self.close_scope();
            // `fallthrough` in the last clause leaves the switch (accepted upstream).
            let to = if falls { bodies.get(ci + 1).copied().unwrap_or(done) } else { done };
            self.jump(to);
        }
        self.targets.pop();
        self.b.switch_to(done);
    }

    // ------------------------------------------------------------- unions

    /// A union's tag: (offset, OIR type), or None for a nil-tagged single-pointer union.
    fn union_tag(&mut self, t: TypeId) -> Option<(u32, Ty)> {
        let tb = self.tt.union_tag_bytes(t).expect("checked layout") as u32;
        if tb == 0 {
            return None;
        }
        let Some(TypeKind::Union(u)) = self.base_kind(t) else { unreachable!() };
        let max = u.variants.iter().map(|&v| self.size(v)).max().unwrap_or(0);
        let ty = match tb {
            1 => Ty::I8,
            2 => Ty::I16,
            4 => Ty::I32,
            _ => Ty::I64,
        };
        Some((max.next_multiple_of(tb), ty))
    }

    /// The tag value of variant `v` (upstream `union_variant_index`: 1-based, 0-based for
    /// `#no_nil` unions; 1 for a non-nil single-pointer union).
    fn variant_tag(&mut self, t: TypeId, v: TypeId) -> u64 {
        if self.union_tag(t).is_none() {
            return 1;
        }
        let Some(TypeKind::Union(u)) = self.base_kind(t) else { unreachable!() };
        let i = u.variants.iter().position(|&x| x == v).expect("variant") as u64;
        if u.no_nil { i } else { i + 1 }
    }

    /// The tag of the union at `p` widened to `I64` (pointer unions: 1 when non-nil).
    fn read_tag(&mut self, t: TypeId, p: ValueId) -> ValueId {
        match self.union_tag(t) {
            Some((off, ty)) => {
                let v = self.load(ty, p, off);
                if ty == Ty::I64 { v } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: ty, to: Ty::I64, a: v }, Ty::I64) }
            }
            None => {
                let v = self.load(Ty::Ptr, p, 0);
                let z = self.iconst(Ty::Ptr, 0);
                let ne = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::Ptr, a: v, b: z }, Ty::I8);
                self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: ne }, Ty::I64)
            }
        }
    }

    /// Does the union at `p` hold variant `vt`?
    fn has_variant(&mut self, ut: TypeId, p: ValueId, vt: TypeId) -> ValueId {
        let tag = self.read_tag(ut, p);
        let want = self.variant_tag(ut, vt);
        let w = self.iconst(Ty::I64, want);
        self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: tag, b: w }, Ty::I8)
    }

    /// Build a union of type `t` holding `v` of variant type `vt`.
    fn make_union(&mut self, t: TypeId, vt: TypeId, v: V) -> V {
        let s = self.temp(t);
        let p = self.slot_addr(s);
        let size = self.size(t);
        self.memzero(p, size);
        self.store_mem(p, vt, v);
        if let Some((off, ty)) = self.union_tag(t) {
            let tag = self.variant_tag(t, vt);
            let tv = self.iconst(ty, tag);
            self.store_at(ty, p, off, tv);
        }
        V::M(p)
    }

    fn type_switch(&mut self, label: Option<Name>, by_ref: bool, x: &'a Expr, clauses: &'a [CaseClause]) {
        let ut = self.ty(x);
        let xv = self.val(x);
        let up = self.mem_of(xv, ut);
        // `switch v in u` switches on a copy, `switch &v in u` on the union itself.
        let up = if by_ref {
            up
        } else {
            let s = self.temp(ut);
            let d = self.slot_addr(s);
            let size = self.size(ut);
            self.copy(d, up, size);
            d
        };
        let ul = self.local_of(up);
        let tag = self.read_tag(ut, up);
        let tagl = self.local_of(tag);
        let bodies: Vec<BlockId> = clauses.iter().map(|_| self.b.new_block()).collect();
        let done = self.b.new_block();
        let default = clauses.iter().position(|c| c.items.is_empty());
        for (ci, cl) in clauses.iter().enumerate() {
            for &item in self.ls(cl.items) {
                let CaseItem::Single(te) = item else { unreachable!() };
                let te = self.ex(te);
                let vt = self.ty(te);
                let want = if vt == TypeId::UNTYPED_NIL { 0 } else { self.variant_tag(ut, vt) };
                let next = self.b.new_block();
                let tv = self.local_get(tagl, Ty::I64);
                let w = self.iconst(Ty::I64, want);
                let c = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: tv, b: w }, Ty::I8);
                self.b.terminate(Term::Br { cond: c, then_: bodies[ci], else_: next });
                self.b.switch_to(next);
            }
        }
        self.jump(default.map_or(done, |d| bodies[d]));
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: None, unlabeled: true, defer_depth: depth });
        for (ci, cl) in clauses.iter().enumerate() {
            self.b.switch_to(bodies[ci]);
            self.defers.push(Vec::new());
            if let Some(&sid) = self.ck.clause_syms.get(&cl.span.lo)
                && let SymKind::Var { ty, .. } = self.ck.syms[sid].kind
                && self.ck.syms[sid].name.is_some_and(|n| self.f.str(n) != "_")
            {
                let up = self.local_get(ul, Ty::Ptr);
                if by_ref {
                    let l = self.local_of(up);
                    self.vars.insert(sid, Var::Ind(l));
                } else {
                    let var = self.new_var(sid, ty);
                    let v = self.load_mem(up, ty);
                    self.store_place(Place::Var(var), ty, v);
                }
            }
            for &st in self.ls(cl.body) {
                self.stmt(self.st(st));
            }
            self.close_scope();
            self.jump(done);
        }
        self.targets.pop();
        self.b.switch_to(done);
    }

    fn branch(&mut self, cond: &'a Expr, then_: BlockId, else_: BlockId) {
        let c = self.expr(cond);
        self.b.terminate(Term::Br { cond: c, then_, else_ });
    }

    // ------------------------------------------------------------- places

    fn place(&mut self, e: &'a Expr) -> Place {
        let e = self.strip(e);
        match e.kind {
            ExprKind::Ident(_) => {
                let Some(sid) = self.ck.ident(e.id) else { return Place::Discard };
                match &self.ck.syms[sid].kind {
                    SymKind::Var { .. } => Place::Var(self.var_of(sid)),
                    _ => Place::Discard,
                }
            }
            ExprKind::Deref(x) => Place::Mem(self.expr(self.ex(x))),
            ExprKind::Selector { x, .. } => {
                let x = self.ex(x);
                let Some(Selection::Field { index, deref }) = self.ck.selections.get(&e.id.0).copied() else { unreachable!("checked selector") };
                let (base, st) = if deref {
                    let pt = self.ty(x);
                    let Some(TypeKind::Pointer(inner)) = self.base_kind(pt) else { unreachable!() };
                    (self.expr(x), inner)
                } else {
                    let xt = self.ty(x);
                    let v = self.val(x);
                    (self.mem_of(v, xt), xt)
                };
                let offs = self.tt.field_offsets(st).expect("checked layout");
                let off = offs[index as usize] as u32;
                Place::Mem(self.ptr_add(base, off))
            }
            ExprKind::Index { x, i } => {
                let (x, i) = (self.ex(x), self.ex(i));
                Place::Mem(self.index_addr(x, i))
            }
            _ => {
                // Not addressable: a temporary holding the value.
                let t = self.ty(e);
                let v = self.val(e);
                Place::Mem(self.mem_of(v, t))
            }
        }
    }

    /// Base address, length (None for multi-pointers) and element type of an indexable
    /// operand.
    fn seq(&mut self, x: &'a Expr) -> (ValueId, Option<ValueId>, TypeId) {
        let xt = self.ty(x);
        if xt.core() == Core::String {
            let v = self.val(x);
            let p = self.mem_of(v, xt);
            return (self.load(Ty::Ptr, p, 0), Some(self.load(Ty::I64, p, 8)), TypeId::int(IntTy::U8));
        }
        let (kind, via_ptr) = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) if inner.core() == Core::Array => (self.base_kind(inner), true),
            k => (k, false),
        };
        match kind {
            Some(TypeKind::Array { len, elem }) => {
                let p = if via_ptr {
                    self.expr(x)
                } else {
                    let v = self.val(x);
                    self.mem_of(v, xt)
                };
                (p, Some(self.iconst(Ty::I64, len)), elem)
            }
            Some(TypeKind::Slice(elem)) => {
                let v = self.val(x);
                let p = self.mem_of(v, xt);
                (self.load(Ty::Ptr, p, 0), Some(self.load(Ty::I64, p, 8)), elem)
            }
            Some(TypeKind::MultiPointer(elem)) => (self.expr(x), None, elem),
            _ => unreachable!("checked index operand"),
        }
    }

    /// Address of `x[i]` (with a bounds check where the length is known).
    fn index_addr(&mut self, x: &'a Expr, i: &'a Expr) -> ValueId {
        let it = self.ty(i);
        if self.has_cf(i) {
            // The index creates blocks: keep the operand's base and length in locals.
            let (base, len, elem) = self.seq(x);
            let bl = self.local_of(base);
            let ll = len.map(|n| self.local_of(n));
            let iv = self.expr(i);
            let iv = self.widen_i64(it, iv);
            let base = self.local_get(bl, Ty::Ptr);
            let len = ll.map(|l| self.local_get(l, Ty::I64));
            return self.elem_addr(base, len, elem, iv);
        }
        let (base, len, elem) = self.seq(x);
        let iv = self.expr(i);
        let iv = self.widen_i64(it, iv);
        self.elem_addr(base, len, elem, iv)
    }

    fn elem_addr(&mut self, base: ValueId, len: Option<ValueId>, elem: TypeId, iv: ValueId) -> ValueId {
        if let Some(n) = len {
            self.b.ins_void(InstKind::BoundsCheck { idx: iv, len: n });
        }
        let es = self.size(elem);
        self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(iv), scale: es, off: 0 }, Ty::Ptr)
    }

    // ------------------------------------------------------------- expressions

    /// Does evaluating `e` create blocks (short-circuit, ternary, diverging call, checked
    /// type assertion)?
    fn has_cf(&self, e: &Expr) -> bool {
        if self.ck.const_of(e.id).is_some() {
            return false;
        }
        let any = |s: &Self, xs: &[ExprId]| xs.iter().any(|&x| s.has_cf(s.ex(x)));
        match e.kind {
            ExprKind::Paren(x) | ExprKind::Unary { x, .. } | ExprKind::Cast { x, .. } | ExprKind::Transmute { x, .. } => self.has_cf(self.ex(x)),
            ExprKind::AddrOf(x) | ExprKind::Deref(x) | ExprKind::Selector { x, .. } => self.has_cf(self.ex(x)),
            ExprKind::Binary { op: BinaryOp::CmpAnd | BinaryOp::CmpOr, .. } | ExprKind::Ternary { .. } | ExprKind::TypeAssert { .. } => true,
            ExprKind::Binary { l, r, .. } | ExprKind::Index { x: l, i: r } => self.has_cf(self.ex(l)) || self.has_cf(self.ex(r)),
            ExprKind::Slice { x, lo, hi } => {
                self.has_cf(self.ex(x)) || lo.is_some_and(|l| self.has_cf(self.ex(l))) || hi.is_some_and(|h| self.has_cf(self.ex(h)))
            }
            ExprKind::FieldValue { value, .. } => self.has_cf(self.ex(value)),
            ExprKind::Compound { elems, .. } => any(self, self.ls(elems)),
            ExprKind::Call { args, .. } => {
                let diverging = matches!(self.ck.call(e.id), Some(CallTarget::Proc(p)) if self.ck.procs[p].diverging);
                diverging || any(self, self.ls(args))
            }
            _ => false,
        }
    }

    /// Evaluate scalar expressions left to right.
    fn eval_list(&mut self, es: &[&'a Expr]) -> Vec<ValueId> {
        self.vals_list(es, None).into_iter().map(Self::scalar).collect()
    }

    /// Evaluate expressions left to right, converted to `tys` when given (assignment
    /// conversions such as union construction). A value that must survive the evaluation
    /// of a later operand that creates blocks is kept in a local or a slot.
    fn vals_list(&mut self, es: &[&'a Expr], tys: Option<&[TypeId]>) -> Vec<V> {
        let mut out: Vec<Result<V, Kept>> = Vec::with_capacity(es.len());
        for (i, e) in es.iter().enumerate() {
            let t = tys.map_or_else(|| self.ty(e), |ts| ts[i]);
            let v = self.val_as(e, t);
            if es[i + 1..].iter().any(|x| self.has_cf(x)) {
                out.push(Err(self.keep(&[(v, t)])[0]));
            } else {
                out.push(Ok(v));
            }
        }
        out.into_iter()
            .map(|k| match k {
                Ok(v) => v,
                Err(k) => self.restore(k),
            })
            .collect()
    }

    fn expr(&mut self, e: &'a Expr) -> ValueId {
        Self::scalar(self.val(e))
    }

    fn val(&mut self, e: &'a Expr) -> V {
        self.val_any(e).expect("expression produces a value")
    }

    /// The value of `e` converted to `target` (implicit conversions: union construction).
    fn val_as(&mut self, e: &'a Expr, target: TypeId) -> V {
        let from = self.ty(e);
        let v = self.val(e);
        self.coerce(v, from, target)
    }

    fn coerce(&mut self, v: V, from: TypeId, to: TypeId) -> V {
        if from == to || to == TypeId::INVALID || from == TypeId::INVALID {
            return v;
        }
        if to.core() == Core::Union && from.core() != Core::Union {
            if from == TypeId::UNTYPED_NIL {
                return self.zero_value(to);
            }
            return self.make_union(to, from, v);
        }
        if self.agg(to) && from == TypeId::UNTYPED_NIL {
            return self.zero_value(to);
        }
        v
    }

    fn val_any(&mut self, e: &'a Expr) -> Option<V> {
        self.ensure_open();
        let t = self.ty(e);
        if let Some(v) = self.ck.const_of(e.id) {
            return Some(self.constant(t, v));
        }
        Some(match e.kind {
            ExprKind::Paren(x) => return self.val_any(self.ex(x)),
            ExprKind::Ident(_) => {
                let sid = self.ck.ident(e.id).expect("resolved identifier");
                if let SymKind::Nil = self.ck.syms[sid].kind {
                    return Some(self.zero_value(t));
                }
                let p = Place::Var(self.var_of(sid));
                self.load_place(p, t)
            }
            ExprKind::Unary { op, x } => {
                let v = self.expr(self.ex(x));
                let mt = self.mt(t);
                let ty = self.sty(t);
                V::S(match op {
                    UnaryOp::Pos => v,
                    UnaryOp::Neg if mt.is_float() => self.b.ins(InstKind::Un { op: UnOp::FNeg, ty, a: v }, ty),
                    UnaryOp::Neg => self.b.ins(InstKind::Un { op: UnOp::Neg, ty, a: v }, ty),
                    UnaryOp::Not | UnaryOp::BitNot if mt.is_boolean() => {
                        let one = self.iconst(Ty::I8, 1);
                        self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I8, a: v, b: one }, Ty::I8)
                    }
                    UnaryOp::BitNot if t.core() == Core::BitSet => {
                        // The complement within the set's range.
                        let Some(TypeKind::BitSet { lo, hi, .. }) = self.base_kind(t) else { unreachable!() };
                        let bits = (hi - lo + 1) as u32;
                        let full = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
                        let m = self.iconst(ty, full);
                        self.b.ins(InstKind::Bin { op: BinOp::Xor, ty, a: v, b: m }, ty)
                    }
                    UnaryOp::BitNot => self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: v }, ty),
                    UnaryOp::Not => unreachable!("checked"),
                })
            }
            ExprKind::Binary { op: op @ (BinaryOp::CmpAnd | BinaryOp::CmpOr), l, r, .. } => {
                let (l, r) = (self.ex(l), self.ex(r));
                let res = self.b.new_local(Ty::I8);
                let lv = self.expr(l);
                self.b.ins_void(InstKind::LocalSet(res, lv));
                let rhs_b = self.b.new_block();
                let done = self.b.new_block();
                let (then_, else_) = if op == BinaryOp::CmpAnd { (rhs_b, done) } else { (done, rhs_b) };
                self.b.terminate(Term::Br { cond: lv, then_, else_ });
                self.b.switch_to(rhs_b);
                let rv = self.expr(r);
                self.b.ins_void(InstKind::LocalSet(res, rv));
                self.jump(done);
                self.b.switch_to(done);
                V::S(self.local_get(res, Ty::I8))
            }
            ExprKind::Binary { op: op @ (BinaryOp::In | BinaryOp::NotIn), l, r, .. } => {
                let (l, r) = (self.ex(l), self.ex(r));
                let (lt, rt) = (self.ty(l), self.ty(r));
                let ab = self.eval_list(&[l, r]);
                let inside = self.bit_set_has(rt, ab[1], lt, ab[0]);
                if op == BinaryOp::In {
                    V::S(inside)
                } else {
                    let one = self.iconst(Ty::I8, 1);
                    V::S(self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I8, a: inside, b: one }, Ty::I8))
                }
            }
            ExprKind::Binary { op, l, r, .. } => {
                let (l, r) = (self.ex(l), self.ex(r));
                let lt = self.ty(l);
                let rt = self.ty(r);
                if op.is_comparison() {
                    let ot = if lt.is_untyped() { rt } else { lt };
                    let ab = self.vals_list(&[l, r], None);
                    V::S(self.compare_v(op, ot, ab[0], ab[1]))
                } else {
                    let ab = self.eval_list(&[l, r]);
                    V::S(self.arith_any(op, t, rt, ab[0], ab[1]))
                }
            }
            ExprKind::Ternary { cond, then_, else_ } => {
                let (cond, then_, else_) = (self.ex(cond), self.ex(then_), self.ex(else_));
                let tb = self.b.new_block();
                let eb = self.b.new_block();
                let done = self.b.new_block();
                if self.agg(t) {
                    let s = self.temp(t);
                    self.branch(cond, tb, eb);
                    for (blk, x) in [(tb, then_), (eb, else_)] {
                        self.b.switch_to(blk);
                        let v = self.val_as(x, t);
                        let p = self.slot_addr(s);
                        self.store_mem(p, t, v);
                        self.jump(done);
                    }
                    self.b.switch_to(done);
                    V::M(self.slot_addr(s))
                } else {
                    let ty = self.sty(t);
                    let res = self.b.new_local(ty);
                    self.branch(cond, tb, eb);
                    for (blk, x) in [(tb, then_), (eb, else_)] {
                        self.b.switch_to(blk);
                        let v = self.expr(x);
                        self.b.ins_void(InstKind::LocalSet(res, v));
                        self.jump(done);
                    }
                    self.b.switch_to(done);
                    V::S(self.local_get(res, ty))
                }
            }
            ExprKind::Cast { x, .. } => self.conversion(self.ex(x), t),
            ExprKind::Transmute { x, .. } => {
                let x = self.ex(x);
                let from = self.ty(x);
                let v = self.val(x);
                let p = self.mem_of(v, from);
                // Through a temporary (the checker guarantees equal sizes).
                let size = self.size(from).max(self.size(t));
                let align = self.align(t).max(self.align(from));
                let s = self.raw_temp(size, align);
                let d = self.slot_addr(s);
                let fsize = self.size(from);
                self.copy(d, p, fsize);
                self.load_mem(d, t)
            }
            ExprKind::Call { args, .. } => match self.ck.call(e.id).expect("checked call") {
                CallTarget::Convert(to) => self.conversion(self.ex(self.ls(args)[0]), to),
                CallTarget::Builtin(b) => self.builtin(b, self.exprs(args)),
                CallTarget::Proc(_) => return self.call_expr(e).into_iter().next().map(|x| x.0),
            },
            ExprKind::AddrOf(x) => {
                let x = self.ex(x);
                let xi = self.strip(x);
                if let ExprKind::Compound { .. } = xi.kind {
                    let xt = self.ty(xi);
                    let v = self.val(xi);
                    V::S(self.mem_of(v, xt))
                } else {
                    match self.place(x) {
                        Place::Mem(p) => V::S(p),
                        Place::Var(var) => V::S(self.var_addr(var)),
                        Place::Discard => unreachable!(),
                    }
                }
            }
            ExprKind::Deref(_) | ExprKind::Selector { .. } | ExprKind::Index { .. } => {
                let p = self.place(e);
                self.load_place(p, t)
            }
            ExprKind::Slice { x, lo, hi } => self.slice(e, self.ex(x), lo.map(|l| self.ex(l)), hi.map(|h| self.ex(h))),
            ExprKind::Compound { elems, .. } => self.compound(e, self.ls(elems)),
            ExprKind::TypeAssert { x, .. } => {
                // The single-value form traps when the union holds another variant (the
                // official compiler panics).
                let x = self.ex(x);
                let ut = self.ty(x);
                let xv = self.val(x);
                let p = self.mem_of(xv, ut);
                let pl = self.local_of(p);
                let ok = self.has_variant(ut, p, t);
                let (good, bad) = (self.b.new_block(), self.b.new_block());
                self.b.terminate(Term::Br { cond: ok, then_: good, else_: bad });
                self.b.switch_to(bad);
                self.b.terminate(Term::Unreachable);
                self.b.switch_to(good);
                let p = self.local_get(pl, Ty::Ptr);
                if self.agg(t) {
                    // A copy, so later changes to the union do not show through.
                    let s = self.temp(t);
                    let d = self.slot_addr(s);
                    let size = self.size(t);
                    self.copy(d, p, size);
                    V::M(d)
                } else {
                    self.load_mem(p, t)
                }
            }
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::HexFloat(_) | ExprKind::Rune(_) | ExprKind::Str(_) => {
                unreachable!("literal without a constant value")
            }
            _ => unreachable!("rejected by the checker"),
        })
    }

    /// The two-value type assertion `v, ok := u.(T)`: the payload when the tag matches,
    /// otherwise the zero value.
    fn type_assert_ok(&mut self, x: &'a Expr, t: TypeId) -> Vec<(V, TypeId)> {
        let ut = self.ty(x);
        let xv = self.val(x);
        let p = self.mem_of(xv, ut);
        let ok = self.has_variant(ut, p, t);
        let s = self.temp(t);
        let d = self.slot_addr(s);
        let size = self.size(t);
        self.memzero(d, size);
        let pl = self.local_of(p);
        let okl = self.local_of(ok);
        let (yes, done) = (self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Br { cond: ok, then_: yes, else_: done });
        self.b.switch_to(yes);
        let d = self.slot_addr(s);
        let p = self.local_get(pl, Ty::Ptr);
        self.copy(d, p, size);
        self.b.terminate(Term::Jump(done));
        self.b.switch_to(done);
        let d = self.slot_addr(s);
        let okv = self.local_get(okl, Ty::I8);
        vec![(self.load_mem(d, t), t), (V::S(okv), TypeId::BOOL)]
    }

    /// The several values of a multi-value expression (a call with several results, or
    /// the two-value type assertion).
    fn multi(&mut self, e: &'a Expr) -> Vec<(V, TypeId)> {
        let inner = self.strip(e);
        if let ExprKind::TypeAssert { x, .. } = inner.kind
            && self.ck.ok_asserts.contains(&inner.id.0)
        {
            let t = self.ty(inner);
            return self.type_assert_ok(self.ex(x), t);
        }
        self.call_expr(inner)
    }

    fn conversion(&mut self, x: &'a Expr, to: TypeId) -> V {
        let from = self.ty(x);
        let v = self.val(x);
        if self.agg(to) || self.agg(from) {
            return self.coerce(v, from, to);
        }
        let v = Self::scalar(v);
        let (fm, tm) = (self.mt(from), self.mt(to));
        let (fo, to_) = (self.sty(from), self.sty(to));
        match (fo, to_) {
            (Ty::Ptr, Ty::Ptr) => V::S(v),
            (Ty::Ptr, t2) => {
                let w = self.b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: v }, Ty::I64);
                V::S(if t2 == Ty::I64 { w } else { self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: t2, a: w }, t2) })
            }
            (f2, Ty::Ptr) => {
                let w = if f2 == Ty::I64 { v } else { self.convert(fm, TypeId::int(IntTy::Uintptr), v) };
                V::S(self.b.ins(InstKind::Cast { op: CastOp::IntToPtr, from: Ty::I64, to: Ty::Ptr, a: w }, Ty::Ptr))
            }
            _ => V::S(self.convert(fm, tm, v)),
        }
    }

    // ------------------------------------------------------------- aggregates

    fn compound(&mut self, e: &'a Expr, elems: &'a [ExprId]) -> V {
        let t = self.ty(e);
        match self.base_kind(t) {
            Some(TypeKind::Struct(st)) => {
                let s = self.temp(t);
                let size = self.size(t);
                let p = self.slot_addr(s);
                self.memzero(p, size);
                let offs = self.tt.field_offsets(t).expect("checked layout");
                for &el in elems {
                    let idx = *self.ck.field_elems.get(&el.0).expect("checked field") as usize;
                    let ve = match self.ex(el).kind {
                        ExprKind::FieldValue { value, .. } => self.ex(value),
                        _ => self.ex(el),
                    };
                    let fty = st.fields[idx].ty;
                    let v = self.val_as(ve, fty);
                    let p = self.slot_addr(s);
                    let dst = self.ptr_add(p, offs[idx] as u32);
                    self.store_mem(dst, fty, v);
                }
                V::M(self.slot_addr(s))
            }
            Some(TypeKind::Array { elem, .. }) => {
                let s = self.temp(t);
                let size = self.size(t);
                let p = self.slot_addr(s);
                self.memzero(p, size);
                let es = self.size(elem);
                for (k, &el) in elems.iter().enumerate() {
                    let (idx, ve) = match self.ex(el).kind {
                        ExprKind::FieldValue { value, .. } => (*self.ck.field_elems.get(&el.0).expect("checked index") as usize, self.ex(value)),
                        _ => (k, self.ex(el)),
                    };
                    let v = self.val_as(ve, elem);
                    let p = self.slot_addr(s);
                    let dst = self.ptr_add(p, idx as u32 * es);
                    self.store_mem(dst, elem, v);
                }
                V::M(self.slot_addr(s))
            }
            Some(TypeKind::Slice(elem)) => {
                let n = elems.len() as u64;
                let at = self.tt.array(n, elem);
                let s = self.temp(at);
                let size = self.size(at);
                let p = self.slot_addr(s);
                self.memzero(p, size);
                let es = self.size(elem);
                for (k, &el) in elems.iter().enumerate() {
                    let v = self.val_as(self.ex(el), elem);
                    let p = self.slot_addr(s);
                    let dst = self.ptr_add(p, k as u32 * es);
                    self.store_mem(dst, elem, v);
                }
                let r = self.temp(t);
                let rp = self.slot_addr(r);
                let d = self.slot_addr(s);
                let nv = self.iconst(Ty::I64, n);
                self.store_at(Ty::Ptr, rp, 0, d);
                self.store_at(Ty::I64, rp, 8, nv);
                V::M(rp)
            }
            Some(TypeKind::BitSet { elem, lo, .. }) => {
                let ty = self.sty(t);
                let acc = self.b.new_local(Ty::I64);
                let z = self.iconst(Ty::I64, 0);
                self.b.ins_void(InstKind::LocalSet(acc, z));
                for &el in elems {
                    let v = self.expr(self.ex(el));
                    let v = self.widen_i64(elem, v);
                    let lov = self.iconst(Ty::I64, lo as u64);
                    let k = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: v, b: lov }, Ty::I64);
                    let one = self.iconst(Ty::I64, 1);
                    let bit = self.b.ins(InstKind::Bin { op: BinOp::Shl, ty: Ty::I64, a: one, b: k }, Ty::I64);
                    let cur = self.local_get(acc, Ty::I64);
                    let n = self.b.ins(InstKind::Bin { op: BinOp::Or, ty: Ty::I64, a: cur, b: bit }, Ty::I64);
                    self.b.ins_void(InstKind::LocalSet(acc, n));
                }
                let r = self.local_get(acc, Ty::I64);
                V::S(if ty == Ty::I64 { r } else { self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: ty, a: r }, ty) })
            }
            _ => unreachable!("checked compound literal"),
        }
    }

    /// Is element `x` (of type `xt`) in the bit_set value `s` of type `st`?
    fn bit_set_has(&mut self, st: TypeId, s: ValueId, xt: TypeId, x: ValueId) -> ValueId {
        let Some(TypeKind::BitSet { lo, hi, .. }) = self.base_kind(st) else { unreachable!() };
        let sv = self.widen_i64(st, s);
        let xv = self.widen_i64(xt, x);
        let lov = self.iconst(Ty::I64, lo as u64);
        let k = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: xv, b: lov }, Ty::I64);
        let span = self.iconst(Ty::I64, (hi - lo) as u64);
        let inr = self.b.ins(InstKind::Icmp { cc: IntCC::Ule, ty: Ty::I64, a: k, b: span }, Ty::I8);
        let sh = self.b.ins(InstKind::Bin { op: BinOp::LShr, ty: Ty::I64, a: sv, b: k }, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let bit = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: sh, b: one }, Ty::I64);
        let b8 = self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: Ty::I8, a: bit }, Ty::I8);
        self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: b8, b: inr }, Ty::I8)
    }

    /// `x[lo:hi]` for arrays, slices, strings and multi-pointers.
    fn slice(&mut self, e: &'a Expr, x: &'a Expr, lo: Option<&'a Expr>, hi: Option<&'a Expr>) -> V {
        let t = self.ty(e);
        let (base, len, elem) = self.seq(x);
        // Keep the base and length across the bound expressions (which may create blocks).
        let bl = self.local_of(base);
        let ll = len.map(|n| self.local_of(n));
        let lov = match lo {
            Some(b) => {
                let bt = self.ty(b);
                let v = self.expr(b);
                self.widen_i64(bt, v)
            }
            None => self.iconst(Ty::I64, 0),
        };
        let lol = self.local_of(lov);
        let es = self.size(elem);
        if hi.is_none() && ll.is_none() {
            // `p[lo:]` on a multi-pointer: a multi-pointer.
            let lov = self.local_get(lol, Ty::I64);
            let base = self.local_get(bl, Ty::Ptr);
            return V::S(self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(lov), scale: es, off: 0 }, Ty::Ptr));
        }
        let hiv = match hi {
            Some(b) => {
                let bt = self.ty(b);
                let v = self.expr(b);
                self.widen_i64(bt, v)
            }
            None => self.local_get(ll.unwrap(), Ty::I64),
        };
        let lov = self.local_get(lol, Ty::I64);
        let n = match ll {
            Some(l) => self.local_get(l, Ty::I64),
            // A multi-pointer: only lo <= hi can be checked.
            None => hiv,
        };
        self.b.ins_void(InstKind::SliceCheck { lo: lov, hi: hiv, len: n });
        let base = self.local_get(bl, Ty::Ptr);
        let d = self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(lov), scale: es, off: 0 }, Ty::Ptr);
        let n = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: hiv, b: lov }, Ty::I64);
        let r = self.temp(t);
        let rp = self.slot_addr(r);
        self.store_at(Ty::Ptr, rp, 0, d);
        self.store_at(Ty::I64, rp, 8, n);
        V::M(rp)
    }

    fn builtin(&mut self, b: Builtin, args: Vec<&'a Expr>) -> V {
        match b {
            Builtin::Len | Builtin::Cap => {
                let x = args[0];
                let xt = self.ty(x);
                let v = self.val(x);
                let p = self.mem_of(v, xt);
                V::S(self.load(Ty::I64, p, 8))
            }
            Builtin::Card => {
                let x = args[0];
                let xt = self.ty(x);
                let v = self.expr(x);
                let v = self.widen_i64(xt, v);
                V::S(self.popcount(v))
            }
            Builtin::SizeOf | Builtin::AlignOf | Builtin::OffsetOf => unreachable!("folded by the checker"),
        }
    }

    /// Population count of an `I64` (SWAR).
    fn popcount(&mut self, x: ValueId) -> ValueId {
        let c = |s: &mut Self, v: u64| s.iconst(Ty::I64, v);
        let bin = |s: &mut Self, op: BinOp, a: ValueId, b: ValueId| s.b.ins(InstKind::Bin { op, ty: Ty::I64, a, b }, Ty::I64);
        let one = c(self, 1);
        let m1 = c(self, 0x5555_5555_5555_5555);
        let t = bin(self, BinOp::LShr, x, one);
        let t = bin(self, BinOp::And, t, m1);
        let x = bin(self, BinOp::Sub, x, t);
        let two = c(self, 2);
        let m2 = c(self, 0x3333_3333_3333_3333);
        let a = bin(self, BinOp::And, x, m2);
        let t = bin(self, BinOp::LShr, x, two);
        let t = bin(self, BinOp::And, t, m2);
        let x = bin(self, BinOp::Add, a, t);
        let four = c(self, 4);
        let m4 = c(self, 0x0f0f_0f0f_0f0f_0f0f);
        let t = bin(self, BinOp::LShr, x, four);
        let x = bin(self, BinOp::Add, x, t);
        let x = bin(self, BinOp::And, x, m4);
        let h = c(self, 0x0101_0101_0101_0101);
        let x = bin(self, BinOp::Mul, x, h);
        let s56 = c(self, 56);
        bin(self, BinOp::LShr, x, s56)
    }

    // ------------------------------------------------------------- calls

    /// A call's results (empty for none).
    fn call_expr(&mut self, e: &'a Expr) -> Vec<(V, TypeId)> {
        let ExprKind::Call { args, .. } = e.kind else { unreachable!() };
        let Some(CallTarget::Proc(pid)) = self.ck.call(e.id) else { unreachable!() };
        let args = self.exprs(args);
        self.call(pid, &args)
    }

    fn call(&mut self, pid: usize, args: &[&'a Expr]) -> Vec<(V, TypeId)> {
        let p = &self.ck.procs[pid];
        let (params, results, diverging, cc) = (p.params.clone(), p.results.clone(), p.diverging, p.cc);
        let lw = p.abi.clone().expect("lowered signature");
        let tys: Vec<TypeId> = args.iter().enumerate().map(|(i, a)| params.get(i).copied().unwrap_or_else(|| self.ty(a))).collect();
        let evaluated = self.vals_list(args, Some(&tys));
        let n = lw.sig.params.len();
        let mut vals: Vec<Option<ValueId>> = vec![None; n];
        let mut extra: Vec<ValueId> = Vec::new();
        for (i, v) in evaluated.into_iter().enumerate() {
            if i < params.len() {
                let (pass, first) = lw.params[i].clone();
                let t = params[i];
                match pass {
                    Pass::Ignore => {}
                    Pass::Scalar(_) => vals[first as usize] = Some(Self::scalar(v)),
                    Pass::Parts(parts) => {
                        let m = self.mem_of(v, t);
                        for (k, x) in self.load_parts(m, t, &parts).into_iter().enumerate() {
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
        let first = match self.callees[pid] {
            Callee::Func(func) => self.b.call_func(func, &flat, ret_ty),
            Callee::Extern(ext) => self.b.call_extern(ext, &flat, n, ret_ty),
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

    // ------------------------------------------------------------- scalar operators

    /// Comparison of two values of type `t` (scalars, strings; slices and unions against
    /// nil).
    fn compare_v(&mut self, op: BinaryOp, t: TypeId, a: V, b: V) -> ValueId {
        let mem_side = |a: V, b: V| match (a, b) {
            (V::M(p), _) | (_, V::M(p)) => p,
            _ => unreachable!("comparison against nil without an aggregate side"),
        };
        let eq_cc = if op == BinaryOp::Eq { IntCC::Eq } else { IntCC::Ne };
        match t.core() {
            Core::String | Core::UntypedString => {
                let (ap, bp) = (self.mem_of(a, TypeId::STRING), self.mem_of(b, TypeId::STRING));
                let (ad, al) = (self.load(Ty::Ptr, ap, 0), self.load(Ty::I64, ap, 8));
                let (bd, bl) = (self.load(Ty::Ptr, bp, 0), self.load(Ty::I64, bp, 8));
                self.helpers.str_cmp = true;
                let f = FuncId(self.nfuncs + HELPER_STR_CMP);
                let c = self.b.call_func(f, &[ad, al, bd, bl], Some(Ty::I64)).unwrap();
                let z = self.iconst(Ty::I64, 0);
                self.compare(op, TypeId::int(IntTy::Int), c, z)
            }
            Core::Slice => {
                // A slice is nil when its data pointer is.
                let m = mem_side(a, b);
                let d = self.load(Ty::Ptr, m, 0);
                let z = self.iconst(Ty::Ptr, 0);
                self.b.ins(InstKind::Icmp { cc: eq_cc, ty: Ty::Ptr, a: d, b: z }, Ty::I8)
            }
            Core::Union => {
                let m = mem_side(a, b);
                let tag = self.read_tag(t, m);
                let z = self.iconst(Ty::I64, 0);
                self.b.ins(InstKind::Icmp { cc: eq_cc, ty: Ty::I64, a: tag, b: z }, Ty::I8)
            }
            Core::BitSet if !matches!(op, BinaryOp::Eq | BinaryOp::NotEq) => {
                let (a, b) = (Self::scalar(a), Self::scalar(b));
                let ty = self.sty(t);
                // a <= b: a & ~b == 0 (strict: and a != b).
                let (x, y) = if matches!(op, BinaryOp::LtEq | BinaryOp::Lt) { (a, b) } else { (b, a) };
                let ny = self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: y }, ty);
                let r = self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: x, b: ny }, ty);
                let z = self.iconst(ty, 0);
                let sub = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty, a: r, b: z }, Ty::I8);
                if matches!(op, BinaryOp::Lt | BinaryOp::Gt) {
                    let ne = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a, b }, Ty::I8);
                    self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: sub, b: ne }, Ty::I8)
                } else {
                    sub
                }
            }
            _ => {
                let m = self.mt(t);
                self.compare(op, m, Self::scalar(a), Self::scalar(b))
            }
        }
    }

    fn compare(&mut self, op: BinaryOp, t: TypeId, a: ValueId, b: ValueId) -> ValueId {
        let ty = self.sty(t);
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
        let cc = match (op, s) {
            (BinaryOp::Eq, _) => IntCC::Eq,
            (BinaryOp::NotEq, _) => IntCC::Ne,
            (BinaryOp::Lt, true) => IntCC::Slt,
            (BinaryOp::Lt, false) => IntCC::Ult,
            (BinaryOp::LtEq, true) => IntCC::Sle,
            (BinaryOp::LtEq, false) => IntCC::Ule,
            (BinaryOp::Gt, true) => IntCC::Sgt,
            (BinaryOp::Gt, false) => IntCC::Ugt,
            (BinaryOp::GtEq, true) => IntCC::Sge,
            (BinaryOp::GtEq, false) => IntCC::Uge,
            _ => unreachable!(),
        };
        self.b.ins(InstKind::Icmp { cc, ty, a, b }, Ty::I8)
    }

    /// Arithmetic, including the bit_set operators (`|`, `&`, `~` as symmetric difference,
    /// `-` and `&~` as difference).
    fn arith_any(&mut self, op: BinaryOp, t: TypeId, rt: TypeId, a: ValueId, b: ValueId) -> ValueId {
        if t.core() == Core::BitSet {
            let ty = self.sty(t);
            return match op {
                BinaryOp::Or | BinaryOp::Add => self.b.ins(InstKind::Bin { op: BinOp::Or, ty, a, b }, ty),
                BinaryOp::And => self.b.ins(InstKind::Bin { op: BinOp::And, ty, a, b }, ty),
                BinaryOp::Xor => self.b.ins(InstKind::Bin { op: BinOp::Xor, ty, a, b }, ty),
                _ => {
                    let nb = self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: b }, ty);
                    self.b.ins(InstKind::Bin { op: BinOp::And, ty, a, b: nb }, ty)
                }
            };
        }
        let m = self.mt(t);
        let rm = self.mt(rt);
        self.arith(op, m, rm, a, b)
    }

    /// Arithmetic on two already-evaluated operands of type `t` (shift amounts may differ).
    fn arith(&mut self, op: BinaryOp, t: TypeId, _amount_ty: TypeId, a: ValueId, b: ValueId) -> ValueId {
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

    fn convert(&mut self, from: TypeId, to: TypeId, v: ValueId) -> ValueId {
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
