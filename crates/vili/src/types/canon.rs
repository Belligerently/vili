//! Canonical type strings and `typeid` values (M4).
//!
//! A `typeid` is upstream's `type_hash_canonical_type`: SipHash-2-4, with upstream's key,
//! over the type's canonical string (`write_type_to_canonical_string`), 0 mapped to 1.
//! Reimplemented from upstream `src/name_canonicalization.cpp` (zlib licence; see
//! `third_party/odin/LICENSE`) for the types Vili supports, so `typeid` values, and the
//! runtime's type table probing, match the official compiler.
//!
//! Procedure parameter and result names are part of a procedure type's interning key, so
//! `proc(a: int)` and `proc(b: int)` get different typeids, as upstream, while type
//! identity ignores the names (`TypeTable::erased`).

use super::table::{CallConv, TypeKind, TypeTable};
use super::{Core, TypeId};

/// Parameter and result names of a procedure type, for its canonical string.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProcNames {
    pub params: Box<[Box<str>]>,
    pub results: Box<[Box<str>]>,
    /// The index of the `..T` parameter (its type is the slice `[]T`).
    pub variadic: Option<usize>,
    /// The name of the `#c_vararg` parameter.
    pub c_vararg: Option<Box<str>>,
}

struct Sip {
    v: [u64; 4],
    buf: [u8; 8],
    used: usize,
    total: usize,
}

impl Sip {
    fn new() -> Sip {
        let (k0, k1) = (0xa659_2ea2_5e04_ac3c_u64, 0xba3c_ba04_ed28_a9ae_u64);
        Sip {
            v: [0x736f_6d65_7073_6575 ^ k0, 0x646f_7261_6e64_6f6d ^ k1, 0x6c79_6765_6e65_7261 ^ k0, 0x7465_6462_7974_6573 ^ k1],
            buf: [0; 8],
            used: 0,
            total: 0,
        }
    }
    fn round(&mut self) {
        let v = &mut self.v;
        v[0] = v[0].wrapping_add(v[1]);
        v[1] = v[1].rotate_left(13) ^ v[0];
        v[0] = v[0].rotate_left(32);
        v[2] = v[2].wrapping_add(v[3]);
        v[3] = v[3].rotate_left(16) ^ v[2];
        v[0] = v[0].wrapping_add(v[3]);
        v[3] = v[3].rotate_left(21) ^ v[0];
        v[2] = v[2].wrapping_add(v[1]);
        v[1] = v[1].rotate_left(17) ^ v[2];
        v[2] = v[2].rotate_left(32);
    }
    fn block(&mut self, m: u64) {
        self.v[3] ^= m;
        self.round();
        self.round();
        self.v[0] ^= m;
    }
    fn write(&mut self, data: &[u8]) {
        self.total += data.len();
        for &b in data {
            self.buf[self.used] = b;
            self.used += 1;
            if self.used == 8 {
                self.block(u64::from_le_bytes(self.buf));
                self.used = 0;
            }
        }
    }
    fn finish(mut self) -> u64 {
        let mut tail = [0u8; 8];
        tail[..self.used].copy_from_slice(&self.buf[..self.used]);
        tail[7] = self.total as u8;
        self.block(u64::from_le_bytes(tail));
        self.v[2] ^= 0xff;
        for _ in 0..4 {
            self.round();
        }
        let r = self.v[0] ^ self.v[1] ^ self.v[2] ^ self.v[3];
        if r == 0 { 1 } else { r }
    }
}

/// The SipHash upstream uses for typeids, of `s`.
pub fn typeid_hash(s: &str) -> u64 {
    let mut h = Sip::new();
    h.write(s.as_bytes());
    h.finish()
}

impl TypeTable {
    /// The `typeid` value of `t` (upstream `lb_typeid`).
    pub fn typeid_of(&self, t: TypeId) -> u64 {
        typeid_hash(&self.canonical(t))
    }

    /// The canonical string of `t` (upstream `type_to_canonical_string`).
    pub fn canonical(&self, t: TypeId) -> String {
        let mut s = String::new();
        self.write_canonical(t, &mut s);
        s
    }

    /// The typeid of the parameter (or result) tuple of procedure type `t` (upstream
    /// `params(...)`, the `Type_Info_Parameters` of a procedure).
    pub fn params_typeid(&self, t: TypeId, results: bool) -> u64 {
        let mut s = String::from("params");
        self.write_params(t, results, &mut s);
        typeid_hash(&s)
    }

    /// Upstream `write_canonical_params`: `(name:T,...)` for the parameters or results of
    /// procedure type `t`.
    fn write_params(&self, t: TypeId, results: bool, s: &mut String) {
        let TypeKind::Proc(p) = self.kind(self.base(t).unwrap_or(t)) else { unreachable!("not a procedure type") };
        let names = self.proc_names(t);
        s.push('(');
        if results {
            for (i, &rt) in p.results.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                if let Some(n) = names.and_then(|n| n.results.get(i)) {
                    s.push_str(n);
                }
                s.push(':');
                self.write_canonical(rt, s);
            }
            s.push(')');
            return;
        }
        for (i, &pt) in p.params.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            if let Some(n) = names.and_then(|n| n.params.get(i)) {
                s.push_str(n);
            }
            s.push(':');
            match (names.and_then(|n| n.variadic), self.kind(pt)) {
                (Some(v), TypeKind::Slice(e)) if v == i => {
                    s.push_str("..");
                    self.write_canonical(*e, s);
                }
                _ => self.write_canonical(pt, s),
            }
        }
        if p.variadic {
            // `#c_vararg name: ..any`
            if !p.params.is_empty() {
                s.push(',');
            }
            s.push_str(names.and_then(|n| n.c_vararg.as_deref()).unwrap_or("args"));
            s.push_str(":#c_vararg..any");
        }
        s.push(')');
    }

    fn write_canonical(&self, t: TypeId, s: &mut String) {
        use std::fmt::Write;
        if let Some(n) = t.predeclared_name() {
            s.push_str(n);
            return;
        }
        match self.kind(t) {
            TypeKind::Predeclared => unreachable!(),
            TypeKind::Named { name, .. } => match self.canon.get(&t) {
                Some(c) => s.push_str(c),
                None => s.push_str(name),
            },
            TypeKind::Pointer(e) => {
                s.push('^');
                self.write_canonical(*e, s);
            }
            TypeKind::MultiPointer(e) => {
                s.push_str("[^]");
                self.write_canonical(*e, s);
            }
            TypeKind::SoaPointer(e) => {
                s.push_str("#soa^");
                self.write_canonical(*e, s);
            }
            TypeKind::Array { len, elem } => {
                let _ = write!(s, "[{len}]");
                self.write_canonical(*elem, s);
            }
            TypeKind::Slice(e) => {
                s.push_str("[]");
                self.write_canonical(*e, s);
            }
            TypeKind::DynArray(e) => {
                s.push_str("[dynamic]");
                self.write_canonical(*e, s);
            }
            // Upstream `write_type_to_canonical_string`: no space after the `;`.
            TypeKind::FixedDynArray { cap, elem } => {
                let _ = write!(s, "[dynamic;{cap}]");
                self.write_canonical(*elem, s);
            }
            TypeKind::Simd { len, elem } => {
                let _ = write!(s, "#simd[{len}]");
                self.write_canonical(*elem, s);
            }
            // Upstream `write_type_to_canonical_string` (M5).
            TypeKind::EnumArray { elem, index, sparse, .. } => {
                if *sparse {
                    s.push_str("#sparse");
                }
                s.push('[');
                self.write_canonical(*index, s);
                s.push(']');
                self.write_canonical(*elem, s);
            }
            TypeKind::Map { key, value } => {
                s.push_str("map[");
                self.write_canonical(*key, s);
                s.push(']');
                self.write_canonical(*value, s);
            }
            TypeKind::Enum(e) => {
                s.push_str("enum ");
                self.write_canonical(e.declared, s);
                s.push_str(" {");
                for (i, (n, v)) in e.fields.iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    let _ = write!(s, "{}={v}", self.names.get(*n));
                }
                s.push('}');
            }
            // Upstream `write_type_to_canonical_string` (M7): no space after `bit_field`.
            TypeKind::BitField(bf) => {
                s.push_str("bit_field");
                self.write_canonical(bf.backing, s);
                s.push_str(" {");
                for (i, f) in bf.fields.iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    let _ = write!(s, "{}:", self.names.get(f.name));
                    self.write_canonical(f.ty, s);
                    let _ = write!(s, "|{}", f.bits);
                    if let Some(tag) = &f.tag {
                        quote_to_ascii(tag, s);
                    }
                }
                s.push_str(" }");
            }
            TypeKind::BitSet { elem, lo, hi, underlying } => {
                s.push_str("bit_set[");
                if elem.core() == Core::Enum {
                    self.write_canonical(*elem, s);
                } else {
                    let _ = write!(s, "{lo}..=");
                    self.write_canonical(*elem, s);
                    let _ = write!(s, "({hi})");
                }
                if let Some(u) = underlying {
                    s.push(';');
                    self.write_canonical(*u, s);
                }
                s.push(']');
            }
            TypeKind::Union(u) => {
                s.push_str("union");
                if u.no_nil {
                    s.push_str("#no_nil");
                } else if u.shared_nil {
                    s.push_str("#shared_nil");
                }
                if u.align != 0 {
                    let _ = write!(s, "#align({})", u.align);
                }
                s.push('{');
                for (i, &v) in u.variants.iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    self.write_canonical(v, s);
                }
                s.push('}');
            }
            // `#soa` arrays (M7, upstream `write_type_to_canonical_string`).
            TypeKind::Struct(super::table::StructType { soa: Some(soa), .. }) => {
                match soa.kind {
                    super::table::SoaKind::Fixed => {
                        let _ = write!(s, "#soa[{}]", soa.count);
                    }
                    super::table::SoaKind::Slice => s.push_str("#soa[]"),
                    super::table::SoaKind::Dynamic => s.push_str("#soa[dynamic]"),
                    super::table::SoaKind::FixedDynamic => s.push_str(&format!("#soa[dynamic; {}]", soa.count)),
                }
                self.write_canonical(soa.elem, s);
            }
            TypeKind::Struct(st) => {
                s.push_str("struct");
                if st.packed {
                    s.push_str("#packed");
                }
                if st.raw_union {
                    s.push_str("#raw_union");
                }
                if st.all_or_none {
                    s.push_str("#all_or_none");
                }
                if st.min_field_align != 0 {
                    let _ = write!(s, "#min_field_align({})", st.min_field_align);
                }
                if st.max_field_align != 0 {
                    let _ = write!(s, "#max_field_align({})", st.max_field_align);
                }
                if st.align != 0 {
                    let _ = write!(s, "#align({})", st.align);
                }
                s.push('{');
                for (i, f) in st.fields.iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    // Upstream tests `EntityFlags_IsSubtype` (`Using | Subtype`) first, so a
                    // `using` field is written "#subtype using name".
                    if f.using {
                        s.push_str("#subtype using ");
                    } else if f.subtype {
                        s.push_str("#subtype ");
                    }
                    s.push_str(self.names.get(f.name));
                    s.push(':');
                    self.write_canonical(f.ty, s);
                    if let Some(tag) = &f.tag {
                        quote_to_ascii(tag, s);
                    }
                }
                s.push('}');
            }
            TypeKind::Proc(p) => {
                s.push_str("proc");
                match p.cc {
                    CallConv::Odin => {}
                    CallConv::Contextless => s.push_str("\"contextless\""),
                    CallConv::C => s.push_str("\"cdecl\""),
                }
                self.write_params(t, false, s);
                if !p.results.is_empty() {
                    s.push_str("->");
                    self.write_params(t, true, s);
                }
            }
        }
    }
}

/// Upstream `quote_to_ascii`: a double-quoted string with non-printable and non-ASCII
/// bytes escaped.
pub(crate) fn quote_to_ascii(text: &str, s: &mut String) {
    use std::fmt::Write;
    s.push('"');
    for c in text.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\x07' => s.push_str("\\a"),
            '\x08' => s.push_str("\\b"),
            '\x0c' => s.push_str("\\f"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            '\x0b' => s.push_str("\\v"),
            c if (' '..='~').contains(&c) => s.push(c),
            c if (c as u32) < 0x80 => {
                let _ = write!(s, "\\x{:02x}", c as u32);
            }
            c if (c as u32) < 0x10000 => {
                let _ = write!(s, "\\u{:04x}", c as u32);
            }
            c => {
                let _ = write!(s, "\\U{:08x}", c as u32);
            }
        }
    }
    s.push('"');
}

#[cfg(test)]
mod tests {
    use super::typeid_hash;

    /// Values printed by the official compiler (`transmute(u64)typeid_of(T)`).
    #[test]
    fn matches_official() {
        assert_eq!(typeid_hash("int"), 17938259813835572428);
        assert_eq!(typeid_hash("string"), 1020167790287567551);
        assert_eq!(typeid_hash("main::Point"), 6271306117735547000);
        assert_eq!(typeid_hash("proc(a:int)->(:bool)"), 13100381818017091560);
        assert_eq!(typeid_hash("struct{a:u8,b:f32}"), 6168509489524358054);
    }
}
