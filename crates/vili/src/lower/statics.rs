//! Static data for constant aggregate initializers (M4): the bytes and relocations of a
//! global or `@(static)` variable initialized with a constant compound literal, as
//! upstream emits constant initializers (`lb_const_value`). The checker accepts only
//! initializers this module can serialize (`Checker::static_foldable`).

use super::*;

pub(super) struct StaticInit<'x> {
    pub f: &'x File,
    pub ck: &'x Checked,
    pub tt: &'x mut TypeTable,
    pub m: &'x mut oir::Module,
    pub strings: &'x mut FxHashMap<Vec<u8>, DataId>,
    pub callees: &'x [Callee],
}

impl StaticInit<'_> {
    /// Write the value of `e` (of target type `t`) at `off` in `st`.
    pub fn fill(&mut self, e: &Expr, t: TypeId, off: u32, st: &mut oir::Static) {
        let mut e = e;
        while let ExprKind::Paren(x) = e.kind {
            e = self.f.expr(x);
        }
        if let Some(v) = self.ck.const_of(e.id).cloned() {
            return self.scalar(&v, t, off, st);
        }
        match e.kind {
            ExprKind::Ident(_) | ExprKind::Selector { .. } => {
                let sid = self.ck.ident(e.id).expect("checked static initializer");
                match self.ck.syms[sid].kind {
                    SymKind::Nil => {}
                    SymKind::ConstExpr { expr, inst, .. } => {
                        let saved = self.ck.inst.replace(inst);
                        let x = self.f.expr(expr);
                        self.fill(x, t, off, st);
                        self.ck.inst.set(saved);
                    }
                    SymKind::Proc(pid) => {
                        let target = match self.callees[pid] {
                            Callee::Func(f) => AddrOf::Func(f),
                            Callee::Extern(x) => AddrOf::Extern(x),
                        };
                        st.relocs.push((off, target));
                    }
                    ref k => unreachable!("static initializer symbol {k:?}"),
                }
            }
            ExprKind::Compound { elems, .. } => {
                let elems = self.f.list(elems);
                match self.tt.kind(self.tt.base(t).unwrap_or(t)).clone() {
                    TypeKind::Struct(s) => {
                        let offs = self.tt.field_offsets(t).expect("checked layout");
                        for &el in elems {
                            let idx = *self.ck.field_elems.get(&self.ck.key(el.0)).expect("checked field") as usize;
                            let ve = match self.f.expr(el).kind {
                                ExprKind::FieldValue { value, .. } => self.f.expr(value),
                                _ => self.f.expr(el),
                            };
                            self.fill(ve, s.fields[idx].ty, off + offs[idx] as u32, st);
                        }
                    }
                    TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. } => {
                        let es = self.tt.layout(elem).expect("checked layout").size as u32;
                        for (k, &el) in elems.iter().enumerate() {
                            let (idx, ve) = match self.f.expr(el).kind {
                                ExprKind::FieldValue { value, .. } => {
                                    (*self.ck.field_elems.get(&self.ck.key(el.0)).expect("checked index") as usize, self.f.expr(value))
                                }
                                _ => (k, self.f.expr(el)),
                            };
                            self.fill(ve, elem, off + idx as u32 * es, st);
                        }
                    }
                    k => unreachable!("static compound literal of {k:?}"),
                }
            }
            ref k => unreachable!("static initializer {k:?}"),
        }
    }

    fn scalar(&mut self, v: &ConstVal, t: TypeId, off: u32, st: &mut oir::Static) {
        let size = self.tt.layout(t).expect("checked layout").size as usize;
        let at = off as usize;
        match v {
            ConstVal::Str(s) => {
                let id = intern_str(self.m, self.strings, s);
                st.relocs.push((off, AddrOf::Data(id, 0)));
                if t.core() == Core::String {
                    st.init[at + 8..at + 16].copy_from_slice(&(s.len() as u64).to_le_bytes());
                }
            }
            _ => {
                let bytes: [u8; 16] = match (v, t.core()) {
                    (ConstVal::Float(f), Core::F32) => {
                        let mut b = [0; 16];
                        b[..4].copy_from_slice(&(f.to_f64() as f32).to_bits().to_le_bytes());
                        b
                    }
                    (ConstVal::Float(f), _) => {
                        let mut b = [0; 16];
                        b[..8].copy_from_slice(&f.to_f64().to_bits().to_le_bytes());
                        b
                    }
                    (ConstVal::Int(i), Core::F32) => {
                        let mut b = [0; 16];
                        b[..4].copy_from_slice(&(i.to_i128().expect("int constant") as f32).to_bits().to_le_bytes());
                        b
                    }
                    (ConstVal::Int(i), Core::F64) => {
                        let mut b = [0; 16];
                        b[..8].copy_from_slice(&(i.to_i128().expect("int constant") as f64).to_bits().to_le_bytes());
                        b
                    }
                    // Two's complement modulo 2^128 (u128 constants of 2^127 and more).
                    (ConstVal::Int(i), _) => {
                        i.to_i128().or_else(|| i.sub(&crate::bignum::BigInt::from_i128(1).shl(128)).to_i128()).expect("int constant").to_le_bytes()
                    }
                    (ConstVal::Bool(b), _) => (*b as i128).to_le_bytes(),
                    (ConstVal::Typeid(x), _) => (self.tt.typeid_of(*x) as i128).to_le_bytes(),
                    (ConstVal::Str(_), _) => unreachable!(),
                };
                st.init[at..at + size].copy_from_slice(&bytes[..size]);
            }
        }
    }
}
