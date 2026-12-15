# M4 report: official runtime compatibility

Vili, an independent Odin compiler in Rust, for Apple Silicon macOS. Brief:
[`m4/BRIEF.md`](../BRIEF.md). Working log with the details behind every section:
[`docs/M4-PROGRESS.md`](../../docs/M4-PROGRESS.md).

The reference is official Odin dev-2026-12 (`709b1cf`, the official macOS arm64 release).
Upstream source is `third_party/odin` at the same commit, with **no local changes**
(`git status --porcelain` is empty). Measurements were taken on this Mac (M2, 8 GB,
macOS 27.2.1) on 2026-12-15. Labels: **[V]** measured or verified here; **[E]** estimate.

Nothing in M4 has been committed or pushed. M3 is commit `29e5467`, local only.

## 1. Summary

**Vili now compiles the pinned, unmodified `base:runtime` with its own native backend.
Programs start the way official Odin programs do:**
1. the runtime's C `main` (`entry_unix.odin`);
2. `default_context()`;
3. the compiler-synthesized `__$startup_runtime` (global initializers, then `@(init)`);
4. the user's `main`;
5. `__$cleanup_runtime` (`@(fini)`).

All of it is linked with Apple's `ld` against libSystem only [V].

What runs on the official runtime, each compared with official `-o:none` on stdout, stderr
and exit status, on the native backend (both register-allocation modes) and on Cranelift
[V]:
- the real context, with the runtime's default and temporary allocators;
- `new`, `make`, `delete`, `append` and the other `@(builtin)` procedures the tests reach;
- maps (the runtime's own hashing and probing);
- dynamic arrays;
- `any`, typeids identical to official's, and the runtime's `Type_Info` records and
  type table;
- type assertions, bounds checks and slice checks reporting through the runtime;
- assertion failures;
- thread-local storage (real Mach-O TLV, across pthreads);
- runtime printing.

Results [V]:
- **Corpus: 260 passed, 0 failed** (§5.1), with 24 runtime programs.
- Generated, fuzzed, ABI-matrix, layout and OIR-level checks: no failures.
- The checker's name resolution agrees with official `-export-semantics` on **37,820 of
  37,833** compared occurrences. All 13 differences are the one documented case (`card`).

**Acceptance criteria (brief §6):**

| Criterion | Status | Evidence |
|---|---|---|
| Vili compiles the pinned, unmodified official runtime with its native backend | **Met** | `vili build --runtime`; upstream tree clean at `709b1cf`; 24 runtime programs and the M4 benchmarks (§6) |
| A representative program runs with real runtime initialization and context | **Met** | runtime corpus; RM1–RM3 and A3 built with the runtime match official output (§6) |
| The native-only compiler stays independent of LLVM and Cranelift | **Met** | `--no-default-features --features native`: dependency graph has no LLVM or Cranelift crate, binary links only libSystem (§5.6) |
| Runtime-backed operations behave as with the official compiler | **Met, for what Vili supports** | §5.1; unsupported features are refused with a positioned `[unsupported]` error, never miscompiled (§7) |
| Existing functionality passes the regression tests | **Met** | run 134, abi 5, reject 75, unsupported 10, package 12 (subset mode kept); fuzz/gen/sem/abi/layout/oir (§5) |
| Remaining limitations documented | **Met** | §7, §8 |

**Not achieved, and why:** full runtime compatibility. The runtime contains features Vili
does not implement yet; programs that reach them are refused, not miscompiled:
- matrices, complex and quaternion types, `#soa`, `bit_field`, enumerated arrays;
- `f16` arithmetic (the runtime is built in its upstream-supported "no f16" configuration);
- 128-bit division;
- struct and array map keys.

None of these are reached by the runtime's startup path, by allocation, or by maps with
basic keys. §7 lists them all.

## 2. New language features

All are compared against official in the corpus; the log names the test of each.

- **Packages:**
  - imports and `base:` collections, with stable package identities (canonical
    directory, deterministic load order);
  - `_os`/`_arch` file suffixes and `#+build` tags;
  - `#+private`;
  - file-scope `when`;
  - the built-in `ODIN_*` constants;
  - `#config` (defaults only; Vili has no `-define`) and `#defined`;
  - `@(builtin)` visibility;
  - the runtime's declarations are checked on demand (§8).
- **Global initialization** in upstream's dependency-then-source order. `@(init)` and
  `@(fini)` run in both modes. Constant aggregate initializers become static data.
- **Procedures:**
  - procedure types, values and indirect calls;
  - nested procedures;
  - default and named arguments, `#caller_location`, `#caller_expression`;
  - the implicit `context` (read through the context pointer; a write copies it into a
    fresh scope-local context, as upstream; a non-Odin procedure creates one with
    `__init_context`).
- **Basic polymorphism:**
  - `$T` parameters, constant parameters and `typeid` parameters;
  - patterns `$T/[]$E`, `^$T`, `[$N]$E`, `[dynamic]$E`, `map[$K]$V` and
    `bit_set[$E; $U]`;
  - group candidates;
  - one instance per binding set, its body checked separately.
- **`any`, `typeid` and type information:**
  - typeids are upstream's SipHash of upstream's canonical type string, reimplemented;
  - `Type_Info` records in the runtime's own layouts, with offsets read from the
    runtime's declarations;
  - upstream's type-table hash layout;
  - type switches and type assertions on `any` and unions.
- **Maps:** upstream's `-dynamic-map-calls` lowering onto the runtime's
  `__dynamic_map_get`/`__dynamic_map_set`, iteration as upstream.
- **Dynamic arrays:** `make`, `append`, `len`, `cap`, indexing and slicing (also through a
  pointer).
- **Other types:**
  - `i128`/`u128`, except division;
  - `#simd` vectors, with the 33 `simd_*` intrinsics lowered to per-lane code;
  - array broadcasting;
  - `cstring` conversions, including through `runtime.cstring_to_string`.
- **Thread-local storage:** `@(thread_local)` globals and statics become real Mach-O TLV
  (`__thread_vars`/`__thread_data`, `_tlv_bootstrap`, TLVP relocations), with upstream's
  diagnostics.
- **Statements and expressions:**
  - `or_return`/`or_else`/`or_break`/`or_continue`;
  - rune iteration;
  - `using` struct fields and subtype conversions;
  - struct, union and array equality;
  - `#assert`/`#panic`;
  - empty compound literals of any type;
  - the runtime's intrinsics.

## 3. Architectural changes

- **The loader** (`loader.rs`) builds one program from many packages and files. File
  selection follows upstream's rules. The source map converts program offsets to
  file-relative positions for every diagnostic and `#location`.
- **The checker** (`check/`) grew from 10 to 19 files. The new ones cover attributes,
  arguments, directives, builtins, intrinsics, maps, polymorphism, type information and
  `or_*` expressions. Results are keyed by (instance, expression), so a generic body can
  be checked once per instance.
- **Lowering is fallible** (brief §2). It returns `Result<Module, Diag>`:
  - an expression or statement it has no translation for gives a positioned
    `[unsupported]` diagnostic;
  - a broken invariant (a panic) is caught at the lowering boundary and reported as a
    positioned `[internal-error]`;
  - the in-process tools treat these as results, so the fuzzer reports a checked program
    the lowering refuses as a failure.

  Fallible lowering immediately exposed one checker gap, which is now fixed (`$name` on a
  variable).
- **`lower.rs` was split into `lower/`**: 13 modules, including statements, calls,
  unions, maps, type information, equality, `#simd`, wide integers and statics.
- **OIR** gained thread-local statics, procedure signatures for indirect calls, and the
  memory operations the runtime needs. The verifier refuses link-time pointers to
  thread-local statics.
- **The native backend** gained Mach-O TLV support:
  - an access is treated as a call by the register allocator;
  - `__thread_vars` descriptors are written into the object file.

  Code generation is otherwise unchanged. In subset mode, the OIR of the M2 scalar and
  M3B aggregate workloads (S3–S5, A1–A3) is byte-identical to the M3 build's [V].
- **Code size** (Rust lines, M3 commit → now) [V]:

  | Crate | M3 | M4 |
  |---|---:|---:|
  | `vili` | 12,960 | 22,875 |
  | `oir` | 2,531 | 2,724 |
  | `codegen_native` | 3,758 | 3,934 |
  | `codegen_cranelift` | 556 | 583 |
  | `difftest` | 6,492 | 6,601 |
- **Kept, as the brief asked:** the 2 GiB type-size limit and the recursive-type
  divergence. The runtime required neither to change.
- **File-relative spans and package identities:** positions are file-relative at every
  output. Storing spans per file is left for incremental compilation (M7).

## 4. Runtime initialization and context

**Executable layout (`vili build --runtime`):**
- The entry symbol is the runtime's own `main` (`entry_unix.odin`, `linkage="strong"`).
- `__$startup_runtime` and `__$cleanup_runtime` are synthesized as upstream does:
  - global initializers in upstream's order;
  - `@(init)` procedures in order;
  - `@(fini)` procedures in reverse order.
- `intrinsics.__entry_point()` is the user's `main`.

**Context:**
- `default_context()` and `__init_context` come from the runtime, unchanged. They install:
  - the heap allocator (libc `malloc`/`calloc`/`realloc`/`free`);
  - the temporary arena allocator (`global_default_temp_allocator_data`, thread-local as
    upstream);
  - the logger and the assertion-failure procedures;
  - the ChaCha8 random generator, whose SIMD refill runs as per-lane code.
- Odin procedures receive the context pointer as the last argument, as upstream does.

**What the program keeps.** It keeps what upstream's minimum dependency set keeps:
- the procedures reachable from the entry point;
- upstream's always-kept list;
- the type information the reached declarations record.

For the empty program, Vili keeps 86 procedures and official keeps 99. The 13 extra in
official are:
- the `f16` conversions and their `f16_round` instances;
- the four matrix bounds handlers;
- `__$init_objc_names`.

The type tables are identical: one slot each (§8).

**Runtime-backed failures report as official does.** Bounds checks, slice checks, type
assertions and assertions all go through the runtime: same message on stderr, same
position, same trap status (133).

## 5. Testing and correctness results

All results below are from the final M4 build [V]. Raw outputs are in
`m4/results/verification/` and `m4/results/semantics/m4/`.

### 5.1 Differential corpus (`difftest corpus`)

Every program is built with official `-o:none` and with Vili:
- native and native-baseline (the two register-allocation modes);
- Cranelift;
- the OIR interpreter, where it applies.

Stdout and exit status are compared. The runtime category also compares stderr.

| Category | M3 | M4 | Compared on |
|---|---:|---:|---|
| run (subset mode) | 112 | **134** passed | official vs 3 Vili backends vs interpreter |
| abi (C objects) | 5 | **5** | official vs 3 backends |
| reject (position + category) | 67 | **75** | official diagnostics |
| unsupported (refused, never miscompiled) | 13 | **10** | |
| runtime (with `base:runtime`) | — | **24** | official vs 3 backends; stdout, stderr, status |
| package (directories) | 7 | **12** | official vs 3 backends vs interpreter |
| **total** | | **260 passed, 0 failed** | |

Six `unsupported` tests were retired because their features are now implemented
(`when`, nested procedures, dynamic arrays, `any`, `min`/`max`, global compound
initializers). Their programs moved to `run/`. Three new ones pin the refusals of struct
map keys, 128-bit division and maps in subset mode. No test was weakened.

The runtime category covers:
- startup and printing;
- allocation, the context, and procedure values;
- assertion, bounds-check and slice-check failures, with and without a context;
- rune iteration;
- maps;
- typeids, including local types and `using` fields;
- `Type_Info` records;
- type-assertion failures;
- thread-local storage across threads, and thread-local initialization;
- broadcasting;
- `or_return`;
- type declaration identity;
- types as typeid values;
- `bit_set` generics with `card`;
- empty compound literals;
- dynamic-array indexing and bounds failures.

### 5.2 Generated and randomized checks

| Check | Result |
|---|---|
| `difftest gen 150 4242` (generated scalar programs) | 150 passed, 0 failed |
| `difftest sem 300 2026` (generated aggregate/pointer/string programs) | 300 passed, 0 failed |
| `difftest abi 400 77` (randomized C↔Odin ABI matrix) | 400 passed, 0 failed; in 51 programs only the official compiler fails (F1/F2, §8) |
| `difftest layout 300 2026` (size/align/offset probes) | 300 passed, 0 failed (27,105 probes) |
| `difftest oir 300 7` (random OIR, interpreter vs every backend) | 300 passed, 0 failed (181,006 OIR instructions) |
| `difftest unwind` (libunwind through every backend's frames) | passed on all 3 backends: driver frame reached, 0 wrong or clobbered callee-saved registers |
| `difftest enc 2000 5` (encoder vs `llvm-mc` and the clang assembler) | 0 failures (1,916 valid instructions; 63 invalid rejected by both) |
| `difftest fuzz 5000 9001` and `fuzz 3000 77` (lexer/parser/checker/lowering robustness, 244 corpus seeds) | 0 failures (166 and 103 mutants accepted and compiled by every backend) |

The fuzzer found one panic during M4's final runs, now fixed:
- the trigger was a direct call to a polymorphic procedure with an argument that does not
  check;
- Vili now reports the argument's error at official's position
  (`reject/m4_poly_arg_undeclared`);
- the panic predates the final changes; it surfaced when a new corpus seed changed the
  mutations.

### 5.3 Checker semantics vs official `-export-semantics` (deferred from M3)

`vili check --export-uses` exports Vili's resolution. `m4/bench/semantics.py` compares it,
occurrence by occurrence, with `odin check -export-semantics:json` on the 165 valid corpus
programs (final build).

| | Occurrences |
|---|---:|
| compared (both sides export) | 37,833 |
| same entity (name, kind, declaration) | **37,820** |
| differ: `card` is a Vili built-in in subset mode, a runtime procedure upstream | 13 |
| types identical / identical after spelling normalization | 34,974 / 1,872 |
| types differ (enum members inside their own body: 51; generic parameters reported as the first instance: 9) | 60 |
| only official exports (fields, foreign parameters, labels, …; oracle limits) | 1,196 |

The comparison found three real divergences, all fixed and tested:
- which type declarations create a new named type (upstream `is_type_distinct`);
- types used as `typeid` values;
- the type of a constant `len`/`cap`: it is an untyped integer upstream, so
  `x: f64 = len("abc")` is valid. Vili gave it type `int` and refused such programs
  (`run/171_len_untyped_constant`).

### 5.4 Equivalent-work fixes found while benchmarking

Comparing what each compiler keeps for the empty program found four more divergences
(log, "equivalent work with the runtime"). All are fixed:
- the type-assertion handlers were kept unconditionally;
- upstream's always-kept procedures were missing;
- the type table was seeded with every basic type;
- the typeid of any struct with a `using` field was wrong: upstream writes such a field
  as `#subtype using`. This one was observable through `type_info_base(...).id`; it is now
  tested by `runtime/024_typeid_using_fields`.

### 5.5 Workspace checks

- `cargo fmt --check`: clean.
- `cargo clippy --workspace --all-targets -D warnings`: clean.
- The native-only configuration under clippy: clean.
- `cargo test --workspace --release`: 54 passed, 0 failed.

### 5.6 Native-only build

`cargo build -p vili --no-default-features --features native` [V]:
- **Dependency graph:** `cfg-if, codegen_native, crc32fast, equivalent, foldhash,
  hashbrown, indexmap, memchr, object, oir, vili`. No LLVM or Cranelift crate.
- **`otool -L`:** `/usr/lib/libSystem.B.dylib` only.
- **Runtime programs:** it built `runtime/008_map_basic`, `015_thread_local_threads`,
  `012_type_info_records` and `023_dynamic_array_index_slice`, each matching official.

### 5.7 Oracle limitations (temporary)

- **Cranelift.** The Cranelift test backend shares Vili's frontend, lowering, OIR verifier
  and ABI lowering. It is therefore an independent oracle only for the native code
  generator. The shared stages are checked against official instead.
- **Interpreter.** The OIR interpreter cannot run runtime programs: it does not model the
  runtime's foreign calls (`write`, `malloc`, `pthread_*`). Runtime programs are compared
  official vs native vs native-baseline vs Cranelift. Everything in subset mode is still
  interpreted.
- **`-export-semantics`.** See the "only official" row in §5.3.

## 6. Compilation speed and memory consumption

All figures in this section are **measured** [V]: instructions retired and peak RSS, which
do not depend on the power source. This Mac ran on battery for every M4 measurement, so
**no wall-clock timings are reported**. The timed suites are ready to run on AC power
(`bash m4/bench/m4_timed.sh`, §6.4). Workloads and harness: `m4/bench/m4_bench.py`.
Raw data: `m4/results/m4-bench/summary.json`; tables: `m4/results/m4-bench/counts.md`.

### 6.1 Equal work: Vili and official compile the same program with the same runtime

**Why this is the first equal-work comparison.** M2 and M3 compared Vili in subset mode,
with no runtime, against official with the runtime; those figures were not equal work. Here
both compilers:
- check, lower and generate code for the program and the same unmodified `base:runtime`;
- build its type information;
- emit an object and link it with Apple `ld`.

**Caveats** (equal in substance, not byte for byte):
- Official checks every runtime declaration; Vili checks the ones the program reaches (§8).
- Official also compiles the 13 procedures Vili does not have (§4).
- Official uses several threads; the instruction counts sum all of them.

**Equal work: both compilers compile and link the program with the same `base:runtime`.** Instructions retired and peak RSS of the compiler process (median of 5, `/usr/bin/time -l`). Both compilers link by running `clang`/`ld` as child processes, which these figures do not include (Vili's R0 phases add up to its whole-process count).

| Workload | lines | official `-o:none` instr (M) | Vili native instr (M) | ratio | official RSS (MiB) | Vili RSS (MiB) | ratio |
|---|---:|---:|---:|---:|---:|---:|---:|
| R0 | 3 | 898 | 101 | 8.9× | 152 | 38 | 4.0× |
| R1 | 7 | 889 | 101 | 8.8× | 152 | 38 | 4.0× |
| S3 | 1,197 | 1,029 | 114 | 9.0× | 154 | 39 | 4.0× |
| S4 | 11,840 | 2,358 | 229 | 10.3× | 174 | 39 | 4.5× |
| S5 | 118,265 | 15,667 | 1,416 | 11.1× | 396 | 83 | 4.8× |
| A1 | 899 | 1,179 | 130 | 9.1× | 157 | 39 | 4.0× |
| A2 | 9,406 | 3,474 | 386 | 9.0× | 190 | 40 | 4.8× |
| A3 | 91,184 | 26,695 | 3,158 | 8.5× | 541 | 146 | 3.7× |

**Other configurations** (instructions in millions; same programs, same runtime unless marked):

| Workload | official `-o:minimal` | Vili native-baseline | Vili Cranelift | Vili native, subset mode (**not equal work**) |
|---|---:|---:|---:|---:|
| R0 | 863 | 103 | 174 | 22 |
| R1 | 851 | 102 | 173 | — |
| S3 | 975 | 117 | 222 | 36 |
| S4 | 2,110 | 246 | 644 | 153 |
| S5 | 13,716 | 1,566 | 4,882 | 1,337 |
| A1 | 1,113 | 134 | 306 | 48 |
| A2 | 3,101 | 412 | 1,480 | 269 |
| A3 | 22,765 | 3,404 | 13,302 | 2,646 |

**Where Vili's instructions go** (native backend, with the runtime; `--timings`, millions):

| Workload | startup | parse | check | lower | verify | codegen | write_object | link |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| R0 | 19 | 50 | 12 | 6 | 1 | 8 | 1 | 1 |
| R1 | 19 | 50 | 13 | 6 | 1 | 8 | 1 | 1 |
| S3 | 19 | 54 | 16 | 10 | 1 | 11 | 1 | 1 |
| S4 | 19 | 81 | 45 | 41 | 5 | 37 | 1 | 1 |
| S5 | 19 | 351 | 333 | 353 | 39 | 294 | 2 | 1 |
| A1 | 19 | 56 | 21 | 14 | 2 | 16 | 1 | 1 |
| A2 | 19 | 99 | 90 | 84 | 8 | 81 | 1 | 1 |
| A3 | 19 | 520 | 977 | 783 | 81 | 736 | 4 | 1 |

The `link` phase counts only Vili's own instructions; `clang` and `ld` run as child processes and are not counted for either compiler.

**Machine-code size: the `__text` section** (bytes, `size -m`):

| Workload | official -o:none | official -o:minimal | Vili native | Vili native-baseline | Vili cranelift | Vili native (subset) |
|---|---:|---:|---:|---:|---:|---:|
| R0 | 30,916 | 21,648 | 38,832 | 99,076 | 33,956 | 52 |
| R1 | 30,964 | 21,676 | 38,872 | 99,176 | 33,996 | — |
| S3 | 52,636 | 37,992 | 53,368 | 147,360 | 45,660 | 14,588 |
| S4 | 247,552 | 184,392 | 183,940 | 579,976 | 150,448 | 145,160 |
| S5 | 2,197,716 | 1,650,268 | 1,490,604 | 4,906,276 | 1,199,712 | 1,451,824 |
| A1 | 60,340 | 44,328 | 80,096 | 202,844 | 78,980 | 30,584 |
| A2 | 312,300 | 232,644 | 429,324 | 1,070,708 | 482,596 | 299,936 |
| A3 | 2,846,492 | 2,118,136 | 3,936,052 | 9,796,616 | 4,475,224 | 3,019,968 |

**Reading the numbers:**
- **Ratio.** With the runtime, Vili's native backend retires **8.5× to 11.1× fewer
  instructions** than official `-o:none`, and peaks at **3.7× to 4.8× less memory**,
  from the empty program to the 118k-line S5.
- **Fixed cost.** For small programs, Vili's fixed cost is about 100M instructions, half of
  it parsing the runtime's 27 files. Official's fixed cost is about 890M.
- **Large aggregate code.** A3 spends most of its instructions in checking and lowering;
  the native backend's code generation is about a quarter of the total.
- **Cranelift** is 1.7× (R0) to 4.2× (A3) more instructions than the native backend for
  the same program, almost all in code generation.

**Code size.** Vili's native code is larger than official `-o:none` on aggregate-heavy
programs (A3 1.38×) and on the runtime alone (R0 1.26×). It is smaller on scalar code
(S5 0.68×). The native-baseline mode is the M2 comparison allocator and is not a
candidate for production. The generated-code speed comparison needs AC power (§6.4).

### 6.2 Subset mode vs runtime mode (not equal work)

The last column of the second table is Vili without the runtime, the configuration of the
M2 and M3 figures. The difference from the native column is what compiling the runtime
costs Vili:

| | R0 | S5 | A3 |
|---|---:|---:|---:|
| runtime-mode cost | 79M | 79M | 512M |

A3 costs more because its runtime use (maps, `any`, type information) reaches more of
the runtime. **The M2/M3 end-to-end ratios against official (5.8× to 11×) should not be
compared with these.**

### 6.3 Frontend: M3 build vs M4 build (scalar code, subset mode)

`difftest frontend` in-process, median of 5, on the same inputs. The OIR is identical in
both builds. Source: `m4/results/frontend-counts/comparison.md`.

| S5 (118k lines) | M3 (`29e5467`) | M4 | change |
|---|---:|---:|---:|
| total instructions | 1,017.3M | 964.0M | −5.2% |
| parse | 251.7M | 272.1M | +8.1% |
| check | 381.5M | 314.2M | −17.6% |
| lower | 344.9M | 339.7M | −1.5% |
| allocation calls | 913k | 650k | −29% |

- The M3B regression the brief asked about (call lowering) is fixed. Five causes were
  found; see the log.
- The parser is 8% slower: it now handles the full runtime grammar (file tags,
  attributes, `when`, directives).
- Against M3A the frontend is still +16% (+47% in lowering). As the brief directs, this
  was not pursued further.

### 6.4 Not yet measured (needs AC power)

`bash m4/bench/m4_timed.sh` runs these in one session, with the M3 and the M4 build:
- the M2 suite (backend, retry, e2e, generated-code runtime);
- the M3A frontend timings;
- the M3B aggregate suite;
- the M4 `e2e` and `runtime` sections: wall-clock compile times and the speed of the
  generated code, with the runtime, against official `-o:none`/`-o:minimal`.

The script refuses to run on battery. Until it has run, M4 reports **no wall-clock or
generated-code speed figures**.

## 7. Remaining incompatibilities

Each language item below is refused with a positioned `[unsupported]` error when a program
reaches it; none is silently miscompiled. The last items (procedure-type names, `-define`)
are behavioural differences instead.

- **Types:**
  - matrices; complex and quaternion numbers;
  - `#soa`; `bit_field`; enumerated arrays;
  - the endian-specific integers (`i32le`, …).

  None of these get `Type_Info` records; type-table lookups for them are absent.
- **`f16`.** The runtime is built with `__ODIN_LLVM_F16_SUPPORTED = false`, the
  configuration upstream uses for backends without f16. `f16` values therefore do not
  exist, and the compiler-rt `f16` conversion exports are not emitted.
- **128-bit integers:**
  - division and remainder;
  - float conversions;
  - `min`/`max`/`abs`/`clamp` and the bit intrinsics;
  - use as enum or `bit_set` backing types.

  A 128-bit integer is passed as a 16-byte aggregate. Apple's C ABI uses an aligned
  register pair, which can differ in `proc "c"` calls when the pair would start in an odd
  register (not yet in the ABI matrix).
- **Maps:**
  - keys of struct, array or `cstring` type;
  - maps in subset mode.
- **Arithmetic on arrays and `#simd` values** (`a + b`). The runtime does not use it.
- **`len`/`cap` of an enum type or a `#simd` vector,** and `len` of a `cstring`.
- **Procedure-type parameter names.** Vili interns procedure types structurally and keeps
  the parameter names of the first signature of each shape. Upstream gives
  `proc(a: int)` and `proc(b: int)` different typeids. Consequence: programs whose type
  table includes `Type_Info_Map` have 2 occupied slots fewer than official, and
  `Map_Info`'s base type has a different typeid. Lookups and printed names are
  unaffected.
- **`-define`.** `#config` always takes its default.
- **Not supported (M5 and later):**
  - `core:` packages (`core:fmt`, `core:c`, …);
  - Objective-C;
  - `asm`;
  - `#load`;
  - `where` clauses (parsed, then refused) and the rest of parametric polymorphism;
  - debug info.

## 8. Deviations and unresolved blockers

**Deviations from upstream behaviour** (documented, none observable in a valid program
except where stated):
1. **Library packages are checked on demand.** Upstream checks every runtime
   declaration; Vili checks the declarations the program reaches.
   - For the unmodified runtime (which has no errors) this changes no output.
   - An error in an unreached runtime declaration would go unreported.
2. **Unreachable user procedures are compiled and kept,** with the types they record.
   Upstream drops them (minimum dependency set). This only affects code size and type
   table size.
3. **`card` in subset mode** is a built-in. With `--runtime` it is the runtime's
   procedure, as upstream.
4. **The procedure-type parameter names** described in §7.

**Deviations from the plan:**
- The brief's list included "Preserve the existing subset mode", and subset mode is kept.
  The original roadmap's "subset mode removed" acceptance line is superseded by that.
- Maps use upstream's `-dynamic-map-calls` lowering (runtime calls), not the inlined
  default. The results and the iteration order are the same.
- Library checking on demand, as above.

**M3 report correction (brief §1):** done in M3-report §15.
- M2's 12.9× was a backend-only comparison (native vs Cranelift on identical OIR).
- The M3 end-to-end ratios against official were not equal work.

§6 now gives the first equal-work comparison.

**Unresolved blockers:** none for the M4 acceptance criteria. The limits on full
runtime compatibility are §7.

**Upstream ABI defects (brief §5): reproducers prepared, not submitted.** Each directory
in `m4/upstream-reproducers/` has:
- a minimal Odin program and a C file;
- `run.sh`;
- the output observed with the official compiler and with Vili;
- a draft issue naming the responsible code in `src/llvm_abi.cpp`.

The defects:
- **F1**, narrow `proc "c"` results not extended: `add_u8(200, 100)` returns 300 to a
  clang `-O2` caller. The cause is `compute_return_type` calling
  `non_struct(..., nullptr)`.
- **F2**, small aggregates on the stack packed in `proc "c"` calls: the C callee reads
  `q=11 t.a=0 t.b=0` and an `s.a` that changes from run to run, instead of
  `9 10 11 12`. The cause is `compute_arg_types` lowering to `iN`.

Vili handles both correctly.

## 9. Recommendations for M5

1. **`core:fmt` hello world, unmodified.** This needs:
   - the rest of parametric polymorphism (`where` clauses, specialization);
   - reflection over `Type_Info`, which M4 already provides;
   - `#load`;
   - `core:os` on darwin, which is mostly foreign calls into libSystem;
   - `core:c`, `core:strings`, `core:unicode/utf8` and `core:mem`.

   The runtime work of M4 is the foundation; most remaining work is in the checker.
2. **Procedure-type identity with parameter names** (§7), before reflection-heavy code
   makes the typeid difference visible.
3. **The missing types**, in the order `core:` reaches them: enumerated arrays and
   `bit_field` first, then complex numbers, `#soa` and matrices.
4. **Keep the equal-work benchmarks.** Re-run `m4/bench/m4_bench.py` (counts on any
   power; timings on AC) with `core:fmt` workloads. Track instructions and RSS against
   official on identical programs.
5. **Frontend cost** (deferred by the brief): the S5 frontend is still +16% over M3A. The
   cause is position tracking and the aggregate-aware paths that scalar code also goes
   through. Revisit only if it shows up in the `core:` measurements.
6. **Decide on the F1/F2 reports** (§10).

## 10. Decisions requiring your approval

1. **Commit M4.** Nothing is committed. Proposed: one commit on `main` after review, as
   for M3.
2. **Submit F1 and F2 upstream.** The draft issues are in `m4/upstream-reproducers/*/README.md`.
3. **Timed benchmarks on AC power.** `bash m4/bench/m4_timed.sh` runs the M2, M3 and M4
   suites with the M3 and M4 builds (§6.4). This Mac was on battery for all of M4's
   measurement, so only power-independent counts are reported.
4. **Start M5** (`core:fmt`), after review.

## 11. Reproduction

```
cargo build --release
./target/release/difftest corpus                      # 260 programs
./target/release/difftest gen 150 4242 ; difftest sem 300 2026 ; difftest abi 400 77
./target/release/difftest layout 300 2026 ; difftest oir 300 7 ; difftest unwind ; difftest fuzz 5000 9001
python3 -I m4/bench/semantics.py m4                     # -export-semantics comparison
VILI_BIN=work/m4-bin/vili python3 -I m4/bench/m4_bench.py counts      # §6, any power source
RESULTS_ROOT=m4/results/frontend-counts VILI_BIN=... DIFFTEST_BIN=... python3 -I m3/bench/frontend.py LABEL
bash m4/bench/m4_timed.sh                               # timed suites, AC power only
m4/upstream-reproducers/F1-narrow-c-results/run.sh ; m4/upstream-reproducers/F2-small-aggregates-on-stack/run.sh
```

**Frozen binaries:**
- `work/m3-commit-bin/`: built from `git archive 29e5467`.
- `work/m4-bin/`: the final M4 build; SHA-256 in `PROVENANCE`.

**Raw results:**
- `m4/results/verification/`
- `m4/results/semantics/m4/`
- `m4/results/m4-bench/`
- `m4/results/frontend-counts/`
