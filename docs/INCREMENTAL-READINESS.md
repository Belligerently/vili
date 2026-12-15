# Incremental-compilation readiness (design only)

**Nothing here is implemented.** Vili has no compilation cache. Every build starts from
source, and the brief forbids claiming incremental compilation before it is built and
validated by edit-replay tests (planned for M7). This document records which
representations would make sound cache keys, and which changes must invalidate which
artifacts. It extends the M3A design (`docs/M3A-PROGRESS.md`, Stage C) with the M3B
additions: aggregates, layouts, ABI lowering, static data and multi-file packages.

## Identifiers: what may and may not be a key

| Identifier | Stable across builds? | Why |
|---|---|---|
| `ExprId`, `StmtId`, `DeclId` (arena indices) | No | They depend on the position of everything before them in the package text |
| `Sym` (interned name) | No | First-occurrence order |
| `TypeId` | No | Creation order in the `TypeTable` |
| `SymId`, procedure index, `GlobalId`/`StaticId`/`DataId`, `SlotId`, `ValueId` | No | Declaration or lowering order |
| Byte offsets (spans) | No | Any edit above them moves them. Multi-file packages concatenate files, so an edit in one file moves the spans of every later file |
| Package path + declaration name | Yes | Odin names are unique per package scope (`foreign import` names per file) |
| Link names (`main.f`, `printf`) | Yes | Derived from package and name, or given by `@(link_name)` |

**Rule.** Every persistent key is a content hash or a (package, name) pair. Transient ids
may appear inside a cached artifact only when the artifact also stores the mapping back
to stable names, as a relocation stores a symbol name rather than a `FuncId`.

## Artifacts and their keys

| Artifact | Proposed key | Contents depend on |
|---|---|---|
| Source file | path + content hash | — |
| Package | directory + sorted file list + each file's hash + target suffix rules | the file set. Adding, removing or renaming a file changes the package, even when no declaration changes |
| Symbol (declaration) | package + name | its declaration's tokens; for constants, the constants it refers to |
| Type | structural hash: kind plus member hashes, with field names, `#packed`/`#align`/`#raw_union`, union flags and bit_set bounds. A named type hashes as package + name, plus a separate *definition hash* | — |
| Type layout | type key + target | the layouts of the members, transitively through by-value containment only. Pointers, slices and procedures are fixed-size and stop propagation |
| Procedure signature | hash of parameter and result types (keys), names of named results, calling convention, `#c_vararg` | — |
| ABI lowering (`abi::lower_sig`) | signature hash + member layouts + `Mode` + **ABI version** | layouts of every aggregate parameter or result (HFA-ness, size, alignment) |
| Procedure body (OIR) | hash of the body's token stream + hashes of every signature, constant, global type and layout it uses | the dependency edges recorded per body |
| Global data | name + type key + constant initializer value | the layout of its type |
| String/data literals | content hash. Today they are deduplicated per module but **named by first occurrence** (`main.$strN`), which is not stable | — |
| Machine code (per function) | OIR body hash + backend id + **codegen version** + settings | — |
| Relocations | stored by target symbol name (stable), never by index | the callee's or data's link name only |

## Invalidation table

| Change | Invalidates |
|---|---|
| Procedure body tokens (signature unchanged) | that procedure's OIR and machine code only. Callers are unaffected: calls and relocations go through the stable link name, and the ABI comes from the unchanged signature |
| Procedure signature | the procedure, every caller's body (argument lowering, multiple-result handling, `sret`), and every procedure-group resolution that considered it as a candidate |
| Constant value | every body and type that folds it: array lengths, `#align`, enum values, bit_set bounds, `when` (future). Through types, this reaches layouts and then ABI lowering |
| Type definition that keeps the layout (e.g. renaming a field, or an enum member's name) | type-checking of every user; the OIR of users that name the changed member |
| Layout-affecting change (field added, removed, reordered or retyped; `#packed`; `#align`; union variants; bit_set range or underlying type) | the layout of every type containing it **by value**, transitively; every signature whose ABI lowering uses one of those layouts (registers vs stack vs indirect can change); every body that copies, zeroes, indexes or selects into those types (offsets and sizes are constants in OIR); every global of those types (static size and initializer bytes) |
| Global variable type or initializer | its static data, plus every body that reads or writes it (the OIR differs for scalar globals and statics) |
| Imported declaration (multi-package, future) | as for the same change within one package, through the reverse-dependency edges across the package boundary. Bodies in the importing package depend on the imported *signature*, *layout* and *constant* hashes, never on the imported bodies |
| File added, removed or renamed in a package | the package key. Then only declarations whose resolution changed (new names shadowing, removed names, duplicate declarations). File order matters only for diagnostics |
| Compilation settings (backend, `-o`, bounds-check mode, future debug info) | all machine code; OIR only for settings that change lowering |
| Target ABI (OS or architecture) | all layouts (pointer size), all ABI lowering, all machine code |
| ABI-lowering version, codegen version, OIR format version | everything downstream of the changed stage. Each stage's version is part of its keys |

## Where the dependency edges come from

- `check::resolve_sym` is the one place where a declaration's references to other
  package-level declarations are resolved, on demand. Recording each (from, to) pair there
  gives the reverse-dependency graph for constants, types and signatures.
- Body dependencies come from the checker's per-expression side tables:
  - `idents` gives referenced symbols;
  - `calls` gives call targets, including the chosen member of a procedure group;
  - `selections` gives field accesses, and with them layouts.
- Layout dependencies come from `TypeTable::layout`, which memoizes per type. A by-value
  containment edge is exactly a recursive `layout()` call.

## What M3B already does that helps

- **Signatures are lowered in one place.** `abi.rs` runs once per procedure and stores the
  result in `ProcInfo::abi`. A cached signature can therefore carry its lowering, together
  with the layouts it consulted.
- **Mostly stable names in object files.** Native objects reference procedures, globals
  and statics by their link names, which derive from package and declaration name. The
  exception is string-literal data, named `main.$strN` in first-occurrence order. A cache
  would need content-hash names for it, so that a new literal earlier in the package does
  not rename every later one. (Objects are byte-identical across runs of the same input;
  M3A determinism checks.)
- **Layouts are per type and pure.** Sizes and offsets depend only on the type structure and
  the target constants in `types/layout.rs`.

## What is still missing (M7)

- Content hashing of tokens, types and signatures, and recording dependency edges.
- A per-package object cache (decision D9) with edit-replay tests that prove cached builds
  identical to clean builds.
- Spans relative to their file, so an edit does not shift diagnostics and spans in later
  files of the package.
- Content-hash names for string and data literals (see above).
