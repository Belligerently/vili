//! Mach-O relocatable object writer: sections, symbols, relocations and compact unwind.
//! The `object` crate only serializes the file format; every byte of code, every
//! relocation and every unwind entry is produced by this backend.

use crate::func::{FuncCode, RelocKind, Sym};
use object::write::{Object, Relocation, SectionId, StandardSection, Symbol, SymbolId, SymbolSection};
use object::{Architecture, BinaryFormat, Endianness, RelocationFlags, SectionFlags, SectionKind, SymbolFlags, SymbolKind, SymbolScope, macho};
use oir::{Linkage, Module};

use object::macho::{ARM64_RELOC_BRANCH26, ARM64_RELOC_PAGE21, ARM64_RELOC_PAGEOFF12, ARM64_RELOC_UNSIGNED};

pub fn write(m: &Module, code: &[FuncCode]) -> Result<Vec<u8>, String> {
    let mut obj = Object::new(BinaryFormat::MachO, Architecture::Aarch64, Endianness::Little);
    let mut bv = object::write::MachOBuildVersion::default();
    bv.platform = macho::PLATFORM_MACOS;
    bv.minos = macho::Version(11 << 16); // macOS 11.0, the official compiler's minimum
    obj.set_macho_build_version(bv);
    obj.set_subsections_via_symbols();
    let text = obj.section_id(StandardSection::Text);

    // Code: each function at a 4-byte aligned offset, in OIR order (deterministic).
    let mut func_syms = Vec::with_capacity(m.funcs.len());
    let mut func_offs = Vec::with_capacity(m.funcs.len());
    for (f, c) in m.funcs.iter().zip(code) {
        let bytes: Vec<u8> = c.words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let off = obj.append_section_data(text, &bytes, 4);
        func_offs.push(off);
        func_syms.push(obj.add_symbol(Symbol {
            name: f.name.as_bytes().to_vec(),
            value: off,
            size: bytes.len() as u64,
            kind: SymbolKind::Text,
            scope: match f.linkage {
                Linkage::Export => SymbolScope::Linkage,
                Linkage::Local => SymbolScope::Compilation,
            },
            weak: false,
            section: SymbolSection::Section(text),
            flags: SymbolFlags::None,
        }));
    }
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
            obj.add_symbol_data(sym, rodata, &d.bytes, 1);
            sym
        })
        .collect();

    let sym_of = |s: Sym| match s {
        Sym::Func(i) => func_syms[i as usize],
        Sym::Extern(i) => extern_syms[i as usize],
        Sym::Global(i) => global_syms[i as usize],
        Sym::Data(i) => data_syms[i as usize],
    };
    for (c, &base) in code.iter().zip(&func_offs) {
        for &(off, kind, s) in &c.relocs {
            let (r_type, r_pcrel) = match kind {
                RelocKind::Branch26 => (ARM64_RELOC_BRANCH26, true),
                RelocKind::Page21 => (ARM64_RELOC_PAGE21, true),
                RelocKind::PageOff12 => (ARM64_RELOC_PAGEOFF12, false),
            };
            obj.add_relocation(
                text,
                Relocation { offset: base + off as u64, symbol: sym_of(s), addend: 0, flags: RelocationFlags::MachO { r_type, r_pcrel, r_length: 2 } },
            )
            .map_err(|e| e.to_string())?;
        }
    }

    // Compact unwind: one 32-byte entry per function (start, length, encoding,
    // personality, LSDA); ld turns these into __TEXT,__unwind_info.
    let cu: SectionId = obj.add_section(b"__LD".to_vec(), b"__compact_unwind".to_vec(), SectionKind::Debug);
    obj.section_mut(cu).flags = SectionFlags::MachO { flags: macho::S_ATTR_DEBUG, reserved2: 0 };
    let mut entries = Vec::with_capacity(32 * code.len());
    for c in code {
        entries.extend_from_slice(&0u64.to_le_bytes());
        entries.extend_from_slice(&(4 * c.words.len() as u32).to_le_bytes());
        entries.extend_from_slice(&c.unwind.to_le_bytes());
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
