//! Mach-O relocatable object writer: sections, symbols, relocations and compact unwind.
//! The `object` crate only serializes the file format; every byte of code, every
//! relocation and every unwind entry is produced by this backend.

use crate::func::{FuncCode, RelocKind, Sym};
use object::write::{Object, Relocation, SectionId, StandardSection, Symbol, SymbolId, SymbolSection};
use object::{Architecture, BinaryFormat, Endianness, RelocationFlags, SectionFlags, SectionKind, SymbolFlags, SymbolKind, SymbolScope, macho};
use oir::{AddrOf, Linkage, Module};

use object::macho::{
    ARM64_RELOC_BRANCH26, ARM64_RELOC_GOT_LOAD_PAGE21, ARM64_RELOC_GOT_LOAD_PAGEOFF12, ARM64_RELOC_PAGE21, ARM64_RELOC_PAGEOFF12, ARM64_RELOC_TLVP_LOAD_PAGE21,
    ARM64_RELOC_TLVP_LOAD_PAGEOFF12, ARM64_RELOC_UNSIGNED,
};

/// Streaming Mach-O writer (M3A): functions are appended as they are compiled, so only one
/// function's machine code is held outside the object at a time. Symbols, relocations and
/// unwind entries are created in the same order as the former whole-module writer, so the
/// output is byte-identical to it.
pub struct Writer<'m> {
    m: &'m Module,
    obj: Object<'static>,
    text: SectionId,
    func_syms: Vec<SymbolId>,
    /// (absolute offset in __text, kind, target), in emission order.
    relocs: Vec<(u64, RelocKind, Sym)>,
    /// (code length in bytes, compact unwind encoding) per function.
    unwind: Vec<(u32, u32)>,
    bytes: Vec<u8>,
}

impl<'m> Writer<'m> {
    pub fn new(m: &'m Module) -> Writer<'m> {
        let mut obj = Object::new(BinaryFormat::MachO, Architecture::Aarch64, Endianness::Little);
        let mut bv = object::write::MachOBuildVersion::default();
        bv.platform = macho::PLATFORM_MACOS;
        bv.minos = macho::Version(11 << 16); // macOS 11.0, the official compiler's minimum
        obj.set_macho_build_version(bv);
        obj.set_subsections_via_symbols();
        let text = obj.section_id(StandardSection::Text);
        Writer { m, obj, text, func_syms: Vec::with_capacity(m.funcs.len()), relocs: Vec::new(), unwind: Vec::with_capacity(m.funcs.len()), bytes: Vec::new() }
    }

    /// Append the next function's code (functions must be added in OIR order).
    pub fn add_func(&mut self, c: &FuncCode) {
        let f = &self.m.funcs[self.func_syms.len()];
        self.bytes.clear();
        self.bytes.extend(c.words.iter().flat_map(|w| w.to_le_bytes()));
        let off = self.obj.append_section_data(self.text, &self.bytes, 4);
        let text = self.text;
        self.func_syms.push(self.obj.add_symbol(Symbol {
            name: f.name.as_bytes().to_vec(),
            value: off,
            size: self.bytes.len() as u64,
            kind: SymbolKind::Text,
            scope: match f.linkage {
                Linkage::Export => SymbolScope::Linkage,
                Linkage::Local => SymbolScope::Compilation,
            },
            weak: false,
            section: SymbolSection::Section(text),
            flags: SymbolFlags::None,
        }));
        self.relocs.extend(c.relocs.iter().map(|&(o, k, s)| (off + o as u64, k, s)));
        self.unwind.push((4 * c.words.len() as u32, c.unwind));
    }

    pub fn finish(self) -> Result<Vec<u8>, String> {
        let Writer { m, mut obj, text, func_syms, relocs, unwind, .. } = self;
        let extern_syms: Vec<SymbolId> = m
            .externs
            .iter()
            .map(|x| {
                obj.add_symbol(Symbol {
                    name: x.name.as_bytes().to_vec(),
                    value: 0,
                    size: 0,
                    kind: SymbolKind::Text,
                    scope: SymbolScope::Linkage,
                    weak: false,
                    section: SymbolSection::Undefined,
                    flags: SymbolFlags::None,
                })
            })
            .collect();
        let data_sec = obj.section_id(StandardSection::Data);
        let global_syms: Vec<SymbolId> = m
            .globals
            .iter()
            .map(|g| {
                let size = (g.ty.bits() / 8) as usize;
                let sym = obj.add_symbol(Symbol {
                    name: g.name.as_bytes().to_vec(),
                    value: 0,
                    size: 0,
                    kind: SymbolKind::Data,
                    scope: SymbolScope::Compilation,
                    weak: false,
                    section: SymbolSection::Undefined,
                    flags: SymbolFlags::None,
                });
                obj.add_symbol_data(sym, data_sec, &g.init.to_le_bytes()[..size], size as u64);
                sym
            })
            .collect();
        let rodata = obj.section_id(StandardSection::ReadOnlyData);
        let data_syms: Vec<SymbolId> = m
            .data
            .iter()
            .map(|d| {
                let sym = obj.add_symbol(Symbol {
                    name: d.name.as_bytes().to_vec(),
                    value: 0,
                    size: 0,
                    kind: SymbolKind::Data,
                    scope: SymbolScope::Compilation,
                    weak: false,
                    section: SymbolSection::Undefined,
                    flags: SymbolFlags::None,
                });
                obj.add_symbol_data(sym, rodata, &d.bytes, u64::from(d.align.max(1)));
                sym
            })
            .collect();

        // Statics (M3B): writable, in __data, with absolute pointer relocations whose
        // addends are stored in place (Mach-O ARM64_RELOC_UNSIGNED). Thread-local statics
        // (M4) hold their initial value in __thread_data; their symbol names the
        // `__thread_vars` descriptor the object writer adds (bootstrap, key, initializer).
        let mut static_at: Vec<(SectionId, u64)> = Vec::with_capacity(m.statics.len());
        let static_syms: Vec<SymbolId> = m
            .statics
            .iter()
            .map(|st| {
                let sym = obj.add_symbol(Symbol {
                    name: st.name.as_bytes().to_vec(),
                    value: 0,
                    size: 0,
                    kind: if st.thread_local { SymbolKind::Tls } else { SymbolKind::Data },
                    scope: SymbolScope::Compilation,
                    weak: false,
                    section: SymbolSection::Undefined,
                    flags: SymbolFlags::None,
                });
                let mut bytes = st.init.clone();
                bytes.resize(st.size as usize, 0);
                for &(off, t) in &st.relocs {
                    let addend: u64 = match t {
                        AddrOf::Data(_, a) | AddrOf::Static(_, a) => a as u64,
                        AddrOf::Func(_) | AddrOf::Extern(_) => 0,
                    };
                    bytes[off as usize..off as usize + 8].copy_from_slice(&addend.to_le_bytes());
                }
                // A zero-sized static still gets a distinct address.
                if bytes.is_empty() {
                    bytes.push(0);
                }
                let sec = if st.thread_local { obj.section_id(StandardSection::Tls) } else { data_sec };
                let off = obj.add_symbol_data(sym, sec, &bytes, st.align.max(1) as u64);
                static_at.push((sec, off));
                sym
            })
            .collect();
        for (k, st) in m.statics.iter().enumerate() {
            let (sec, sec_off) = static_at[k];
            for &(off, t) in &st.relocs {
                let target = match t {
                    AddrOf::Data(d, _) => data_syms[d.index()],
                    AddrOf::Static(x, _) => static_syms[x.index()],
                    AddrOf::Func(f) => func_syms[f.index()],
                    AddrOf::Extern(x) => extern_syms[x.index()],
                };
                obj.add_relocation(
                    sec,
                    Relocation {
                        offset: sec_off + off as u64,
                        symbol: target,
                        addend: 0,
                        flags: RelocationFlags::MachO { r_type: ARM64_RELOC_UNSIGNED, r_pcrel: false, r_length: 3 },
                    },
                )
                .map_err(|e| e.to_string())?;
            }
        }
        let sym_of = |s: Sym| match s {
            Sym::Func(i) => func_syms[i as usize],
            Sym::Extern(i) => extern_syms[i as usize],
            Sym::Global(i) => global_syms[i as usize],
            Sym::Data(i) => data_syms[i as usize],
            Sym::Static(i) => static_syms[i as usize],
        };
        for &(offset, kind, s) in &relocs {
            let (r_type, r_pcrel) = match kind {
                RelocKind::Branch26 => (ARM64_RELOC_BRANCH26, true),
                RelocKind::Page21 => (ARM64_RELOC_PAGE21, true),
                RelocKind::PageOff12 => (ARM64_RELOC_PAGEOFF12, false),
                RelocKind::GotPage21 => (ARM64_RELOC_GOT_LOAD_PAGE21, true),
                RelocKind::GotPageOff12 => (ARM64_RELOC_GOT_LOAD_PAGEOFF12, false),
                RelocKind::TlvPage21 => (ARM64_RELOC_TLVP_LOAD_PAGE21, true),
                RelocKind::TlvPageOff12 => (ARM64_RELOC_TLVP_LOAD_PAGEOFF12, false),
            };
            obj.add_relocation(text, Relocation { offset, symbol: sym_of(s), addend: 0, flags: RelocationFlags::MachO { r_type, r_pcrel, r_length: 2 } })
                .map_err(|e| e.to_string())?;
        }

        // Compact unwind: one 32-byte entry per function (start, length, encoding,
        // personality, LSDA); ld turns these into __TEXT,__unwind_info.
        let cu: SectionId = obj.add_section(b"__LD".to_vec(), b"__compact_unwind".to_vec(), SectionKind::Debug);
        obj.section_mut(cu).flags = SectionFlags::MachO { flags: macho::S_ATTR_DEBUG, reserved2: 0 };
        let mut entries = Vec::with_capacity(32 * unwind.len());
        for &(len, enc) in &unwind {
            entries.extend_from_slice(&0u64.to_le_bytes());
            entries.extend_from_slice(&len.to_le_bytes());
            entries.extend_from_slice(&enc.to_le_bytes());
            entries.extend_from_slice(&[0u8; 16]);
        }
        obj.set_section_data(cu, entries, 8);
        for (k, &s) in func_syms.iter().enumerate() {
            obj.add_relocation(
                cu,
                Relocation {
                    offset: 32 * k as u64,
                    symbol: s,
                    addend: 0,
                    flags: RelocationFlags::MachO { r_type: ARM64_RELOC_UNSIGNED, r_pcrel: false, r_length: 3 },
                },
            )
            .map_err(|e| e.to_string())?;
        }
        obj.write().map_err(|e| e.to_string())
    }
}
