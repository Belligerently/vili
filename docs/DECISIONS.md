# Architectural decisions

Written in M7, with §15–16 added in M7.5 (AI-assisted, no independent review). Every entry is taken from the repository's own records: milestone reports,
`docs/`, `ROADMAP.md`, the M7 work log, and module comments. Alternatives are listed only
when a record names them. Where the record is thin, the entry says so, and where no
rationale was recorded, it says "rationale not recorded". Decision ids such as D2a, D8
and D10 come from the project plan of 2026-12-13. The plan itself is not in the
repository; the ids are cited by `docs/M1-PROGRESS.md`, `docs/M1-SUBSET.md`,
`docs/PROVENANCE.md` and the M1/M2 reports. Paths are repository-relative.

---

## 1. A backend-neutral IR (OIR) of typed locals and block-local values

- **Context.** M1 needed one IR for an interpreter, a temporary backend and a planned native backend. The plan called for "SSA with block parameters".
- **Decision.** OIR is a CFG of blocks:
  - single-assignment values, used only inside their block;
  - typed function locals as the only cross-block storage;
  - no phis or block parameters.

  The Odin convention's `context` is an explicit trailing `Ptr` parameter. Aggregates are memory; ABI lowering happens before OIR, so backends see only scalar signatures.
- **Alternatives recorded.** Block-parameter SSA (the plan). M2 re-examined it and recommended "not now"; an optimizing tier could build SSA from the locals (mem2reg).
- **Trade-offs accepted.**
  - Lowering is short and the interpreter trivial; the single-pass backend gets exact per-block allocation.
  - An optimizing tier would need SSA construction.
  - Values cannot live in registers across blocks except through locals (`docs/ARCHITECTURE.md:87`).
- **Enforced by.** The verifier (`crates/oir/src/verify.rs:188-206`).
- **Recorded in.**
  - `docs/M1-PROGRESS.md:62-63` (decisions 1 and 2);
  - `m1/report/M1-report.md:207`, `:218` (weakness 1);
  - `m2/report/M2-GateB-report.md:569`, `:592`;
  - `crates/oir/src/lib.rs:126-129` (scalar signatures).

## 2. Cranelift as a temporary backend, then as a test oracle only

- **Context.** M1 needed working object files before an original backend existed.
- **Decision (D2a).** Cranelift is approved only as a temporary prototyping and benchmarking backend:
  - it is confined to `crates/codegen_cranelift` and removable by a feature flag;
  - after Gate B it stays as an independent differential oracle "until native reaches M6 parity", "deletable at any time";
  - release builds are native-only, and CI checks that the dependency graph has no Cranelift or LLVM.
- **Alternatives recorded.** None for M1 itself. Plan decision D2 (no backend committed until Gate B) is cited only in the research record ([RESEARCH.md](../RESEARCH.md)), a secondary document.
- **Trade-offs accepted.**
  - Apple-specific workarounds live in the temporary crate: a padded signature for C varargs (`docs/M1-PROGRESS.md:71`).
  - Cranelift is a weaker oracle than its separate code generator suggests, because it shares Vili's frontend, lowering and `abi.rs` (`m3/report/M3-report.md:325`).
  - It refuses `alloca` (`crates/codegen_cranelift/src/lib.rs:234`). Its atomics are all sequentially consistent (`m7/report/WORKLOG.md:128`).
- **Recorded in.**
  - `docs/M1-PROGRESS.md:23`;
  - `docs/PROVENANCE.md:94`;
  - `crates/codegen_cranelift/src/lib.rs:1-4`;
  - `m2/report/M2-GateB-report.md:654`;
  - `docs/ARCHITECTURE.md:40`.

## 3. An original AArch64 backend, and no LLVM dependency

- **Context.**
  - M0 measured LLVM at 55–81% of the official compiler's own time in debug builds, mostly machine-code and object generation: "precisely the part a single-pass native backend would replace".
  - M1 recommended a bounded feasibility experiment (D11).
- **Decision.** Gate B (M2) adopted the original native backend (`codegen_native`):
  - its own encoder, single-pass allocation, Apple ABI, compact unwind, and the `object` crate for serialization only;
  - it is "the intended long-term default code generator for development builds".

  The default was switched from Cranelift to native after the M3 review (2026-12-14).
- **Alternatives recorded.**
  - **Cranelift**, measured: native generated code 8–22× faster (geometric mean 12.9×), with equal run time.
  - **LLVM**, not measured as an equal-work comparison: "no LLVM 22 measurement" is listed as a deviation, and the 10×-vs-LLVM target "was not measured as defined".
- **Trade-offs accepted** (recorded as weak spots):
  - about 2× Cranelift's stack traffic under register pressure;
  - larger frames;
  - peak memory not lower than Cranelift's;
  - every new instruction form needs encoder validation;
  - maintenance of an own backend ("small enough to own").

  The record is thin on rejecting LLVM: it rests on M0's cost share. No LLVM-based design was evaluated.
- **Recorded in.**
  - `m0/report/M0-report.md:12-13`;
  - `m1/report/M1-report.md:224-251`;
  - `m2/report/M2-GateB-report.md:18-48`, `:577`, `:626-643`, `:645-665`;
  - `m3/report/M3-report.md:16-22`, `:898-902`;
  - `docs/ARCHITECTURE.md:40`;
  - `crates/codegen_native/src/lib.rs:1-8`.

## 4. Linking with the system linker through `clang`

- **Decision.** Vili writes one Mach-O object and links it with `clang`, which runs Apple `ld` (ad-hoc signing). It does not use its own linker.
- **Context and rationale.** M0 measured `ld` at 36–45 ms for typical programs, 2–14% of a debug build; `dsymutil` is the costlier step. M0's verdict: "An own linker is not justified now", to be re-measured in M7 on incremental rebuilds. The roadmap repeats it: "A custom linker is not planned unless measurements show Apple `ld` dominates rebuilds."
- **Alternatives recorded.** An own linker, deferred.
- **Trade-offs accepted.** A dependency on Xcode command-line tools and `clang` at build time. The link step is outside Vili's control.
- **Recorded in.**
  - `m0/report/M0-report.md:25`, `:167-169`, `:308`, `:334`;
  - `docs/M1-PROGRESS.md:24`;
  - `ROADMAP.md:156`;
  - `docs/ARCHITECTURE.md:25`.

## 5. Compiling the upstream `base:runtime` (and `core`) unmodified

- **Decision.** Since M4, Vili compiles the pinned upstream `base:runtime` (`dev-2026-12`, `709b1cf`) without modification. Programs start as official ones do. The release ships upstream `base` and `core` "unmodified, tracked files only".
- **Alternatives recorded.** Subset mode without a runtime (§6).
- **Rationale.** Thin. The reports state the decision and its evidence (upstream tree clean at `709b1cf`) but no argument against patching or replacing the runtime. The secondary research draft cites a plan decision D4, "reuse upstream `base/`, `core/`, `vendor/` by reference" ([RESEARCH.md](../RESEARCH.md)). No primary record of D4 was found.
- **Trade-offs accepted.**
  - Every runtime construct must be supported by the frontend and backends, which drove M4–M5.
  - Behaviour that depends on the runtime (maps through `-dynamic-map-calls`, `card`) follows upstream.
- **Recorded in.**
  - `m4/report/M4-report.md:16-24`, `:50`, `:527-532`;
  - `docs/PROVENANCE.md:134`;
  - `ROADMAP.md:69-73`.

## 6. Subset mode: introduced as temporary, kept, then made non-default (not removed)

- **Context.** M1 compiled a scalar subset without the runtime.
- **Decision history.**
  1. **M1 (D8).** Subset mode is "temporary and documented". A C `main` calls `main.main(null)`, and the context pointer is still present (null) so that subset mode "will not leak into code generation later".
  2. **M4.** Subset mode was kept, because the brief said "Preserve the existing subset mode". The original roadmap's "subset mode removed" acceptance line was "superseded by that".
  3. **M5.5 (backlog R-25).** Runtime mode became the default; `--subset` selects the M1 mode.
- **Current state.** Subset mode still exists: `crates/vili/src/main.rs:65`, `:97-99`, `:267`. **It was not removed**, so a decision record that says "its removal" would be wrong.
- **Trade-offs accepted.**
  - Two program shapes to test. The corpus `run` suite runs in subset mode (`m4/report/M4-report.md:219`).
  - Subset-only behaviour (`card` as a built-in) differs from upstream (`m4/report/M4-report.md:524-525`).
  - Benchmarks in subset mode are not equal work (`m4/report/M4-report.md:341`, `:423`).
- **Recorded in.**
  - `docs/M1-SUBSET.md:9-12`;
  - `docs/M1-PROGRESS.md:63-64`;
  - `m4/report/M4-report.md:529-531`;
  - `m5.5/report/RELEASE-BACKLOG.md:74`.

## 7. Refuse with `[unsupported]` rather than compile best-effort

- **Decision.**
  - Anything outside what Vili implements is refused with an `[unsupported]` diagnostic that names the feature, and "is never silently accepted".
  - A standing rule: "No milestone closes with a known miscompilation."
  - Where the official compiler's behaviour is undefined, crashes, or violates the C ABI, Vili refuses the construct rather than copy it.
- **M7 examples.**
  - Atomics on big-endian enums, and big-endian enums in `"c"` signatures, "refused as unsupported rather than miscompiled".
  - `c_va_arg` of an aggregate: the official compiler crashes, so "there is no reference behaviour to match".
  - Structs as `#c_vararg` elements: Vili "refuses such structs rather than copy either behaviour".
- **Enforcement.**
  - The `tests/odin/unsupported/` suite.
  - The checker detects these cases. Lowering keeps a positioned fallback refusal and turns panics into `[internal-error]` diagnostics (`crates/vili/src/lower/guard.rs:1-10`).
- **Alternatives recorded.** None explicitly; the rule is stated as a contract.
- **Trade-offs accepted.**
  - Real programs stop at the first unsupported feature ("Most real projects stop at a named unsupported feature").
  - Some refusals outlived their reason: the `#raw_union` literal refusal "since M5.5 with no recorded reason" was lifted in M7.
- **Recorded in.**
  - `docs/M1-SUBSET.md:5`;
  - `docs/M1-PROGRESS.md:40-42`;
  - `docs/ARCHITECTURE.md:58`;
  - `docs/ABI.md:73`;
  - `ROADMAP.md:29`;
  - `m5.5/report/HARDENING-REPORT.md:11`;
  - `m7/report/WORKLOG.md:537`, `:566-570`, `:656-659`, `:686-690`.

## 8. The OIR interpreter as the reference executor

- **Decision.** `oir::interp` defines OIR semantics.
  - Every backend is compared against it on random OIR (`difftest oir`, `oirmem`).
  - It uses the real libc stdout, so buffering and traps match native executables.
  - Memory errors trap with a named kind.
  - Since M6, the OIR cleanup folds constants with the interpreter's own evaluation functions, "so the folded value is the interpreter's by construction".
- **Alternatives recorded.** None.
- **Trade-offs accepted.**
  - It cannot run programs that use `base:runtime`.
  - Its pointer encoding makes address-dependent programs incomparable with native code.
  - Its host implements few libc calls.
- **Recorded in.**
  - `docs/M1-PROGRESS.md:22`, `:68`, `:82`;
  - `docs/OIR-MEMORY.md:90-109`;
  - `docs/ARCHITECTURE.md:69`;
  - `crates/oir/src/opt.rs:18-21`;
  - `m1/report/M1-report.md:207`.

## 9. Single-pass, block-local register allocation (Fast) with a Baseline reference

- **Context.** M1 recommended "TPDE/Liftoff style" single-pass selection and allocation.
- **Decision.**
  - Instruction selection, register assignment and encoding happen in one forward pass per function, straight from OIR with no machine IR.
  - Values: a linear scan per block.
  - Locals: homes ranked by accesses × 8^loop-depth.
  - Coalescing into homes and ABI registers.
  - `native-baseline` keeps everything in slots as the unoptimized reference.
- **Evolution.**
  - M2 spilled the new value on exhaustion, chosen for "simplicity".
  - M3A added next-use eviction.
  - M6 added caller-saved homes for locals live across no call, plus definite assignment.
  - M6.5 added home sharing between non-interfering locals.
- **Alternatives recorded.**
  - Graph colouring and regalloc2, used by Cranelift as the comparison: under pressure it gives about half the stack traffic.
  - Global liveness, live-range splitting and rematerialization are listed as "Not done (deliberately)".
  - A stronger allocator is planned for M9.
- **Trade-offs accepted.**
  - More spills under pressure and larger frames than regalloc2.
  - Compile speed: 8–22× faster than Cranelift.
- **Recorded in.**
  - `m1/report/M1-report.md:230`;
  - `m2/report/M2-GateB-report.md:157-188`, `:569-570`;
  - `docs/M3A-PROGRESS.md:350-376`;
  - `docs/NATIVE-BACKEND.md:141-186`, `:292-325`, `:347-392`;
  - `crates/codegen_native/src/func.rs:1-26`;
  - `ROADMAP.md:165`.
- **Record is partly stale.** `docs/NATIVE-BACKEND.md:164` still says "Nothing is evicted", and `:170` says "with calls, callee-saved registers only".

## 10. Per-function code generation with streaming object writing

- **Decision.**
  - The frontend lowers the whole program to one OIR module, which is verified once.
  - The native backend then handles one function at a time: copy, cleanup, code generation into reused buffers (`Scratch`, bounded by `RETAIN`), then append to a streaming `macho::Writer`.
- **Context and rationale.**
  - M2 found native's peak memory no better than Cranelift's "because native holds all machine code until the object is written". It recommended streaming object writing and per-function vector reuse (done in M3A).
  - Per-function machine code depends only on its own OIR and the signatures and symbols it references. That is the property M7 caching would key on.
- **Alternatives recorded.** For M7: per-package objects (D9) versus per-function sections, an open choice.
- **Trade-offs accepted.**
  - Relocations still name module-local indices (`Sym::Func(u32)`), so a cached function cannot yet be reused in another module.
  - Compile timing cannot separate allocation from encoding (`crates/codegen_native/src/lib.rs:26-29`).
- **Recorded in.**
  - `m2/report/M2-GateB-report.md:28-31`, `:594-597`, `:681`;
  - `m3/report/M3A-report.md:47`, `:94`, `:260-261`;
  - `crates/codegen_native/src/lib.rs:38-83`;
  - `docs/NATIVE-BACKEND.md:223-236`;
  - `docs/INCREMENTAL-READINESS.md:1-40`.

## 11. Differential testing against the pinned official compiler as the oracle

- **Decision.**
  - "Every supported feature is tested differentially against the pinned official Odin compiler" (`dev-2026-12`, `709b1cf`; plan D3).
  - Correctness "is established by comparison rather than by review".
  - Diagnostics must match the official compiler in position and category, not wording (D10).
  - Other oracles: the interpreter (§8), `llvm-mc` and `clang` for encodings, the system unwinder, and clang for the C ABI.
- **Alternatives recorded.** None as such. Where the official compiler deviates from the C ABI, Vili follows clang for `"c"` procedures and the official compiler for the Odin convention, which it defines.
- **Trade-offs accepted.**
  - Official defects must be matched, recorded or avoided. M7 examples:
    - `count_*` on big-endian integers is matched although inconsistent;
    - the non-terminating `bit_set[E; u16be]` iteration is not matched;
    - the constant-index `#load` defect is avoided in tests.
  - Observed `-o:none` behaviour (float→int saturation, division traps) is pinned and may change with a new pin.
- **Recorded in.**
  - `ROADMAP.md:30`;
  - `docs/ARCHITECTURE.md:89-101`;
  - `docs/M1-SUBSET.md:110`;
  - `docs/ABI.md:84-114`;
  - `m1/report/M1-report.md:208-212`, `:222`;
  - `m7/report/WORKLOG.md:574-588`.

## 12. A block-local OIR cleanup instead of a global optimizer (M6)

- **Decision.** Before Fast-mode code generation, each function gets a linear, block-local pass:
  - forwarding on private slots;
  - local forwarding;
  - constant folding and address folding;
  - dead code.

  It changes no control flow and moves no code. Baseline mode skips it.
- **Rationale.** It is "deliberately *local*: no global dataflow, no code motion, no change to the control-flow graph, so it keeps the native backend's development-build compile times" (`crates/oir/src/opt.rs:3-5`).
- **Alternatives recorded.** Global optimizations (inlining, bounds-check elimination, a stronger allocator) are deferred to M9.
- **Trade-offs accepted.**
  - Cross-block work is out of reach: matmul stays 1.83× behind (`m6/report/M6-report.md:643`), and copies between locals are not removed (`:592`).
  - M6 still made compiling slower (53–78% more code-generation instructions). M6.5 recovered it.
  - In production, the pass's output is not re-verified; see [INVARIANTS.md](INVARIANTS.md) §4, V18.
- **Recorded in.**
  - `crates/oir/src/opt.rs:1-33`;
  - `docs/ARCHITECTURE.md:71`, `:87`;
  - `docs/NATIVE-BACKEND.md:260-290`;
  - `m6/report/M6-report.md:105-125`;
  - `ROADMAP.md:132-134`, `:165`.

## 13. Over-aligned records: OIR slots stay at alignment ≤ 16 (M7)

- **Decision.**
  - Records may have `#align(N)` up to 4096; above that is refused as unsupported (upstream has no limit). Basic types keep the maximum of 16.
  - OIR stack slots stay at alignment ≤ 16, "so the backends are unchanged". Lowering over-allocates an over-aligned slot by `N - 16` bytes and rounds its address up.
  - Statics may be aligned up to 4096 (a verifier rule changed).
- **Rationale.** "Backends are unchanged"; the 4096 cap "bounds the waste" of over-allocation (`crates/vili/src/types/layout.rs:23-25`). Other alternatives, such as aligning slots in the backends' frames: not recorded.
- **Trade-offs accepted.**
  - Up to `N - 16` wasted bytes per over-aligned slot.
  - The rounded address goes through `PtrToInt`, so the M6 cleanup treats such slots as escaped (`crates/oir/src/opt.rs:7-11`; an inference from the code, not recorded).
  - `alloca` aligns separately in the backend.
- **Recorded in.**
  - `m7/report/WORKLOG.md:509-552`;
  - `crates/vili/src/lower.rs:921-947`;
  - `crates/oir/src/verify.rs:101-104`.

## 14. Representation of endian-specific types

- **Decision (two representations).**
  - **Endian-specific integers and floats (M5).** "An endian-specific value holds its stored bytes": big-endian values are byte-swapped in registers too, and arithmetic converts to native and back.
  - **Enums and bit_sets with an endian-specific base (M7).** "Values are native in registers and kept in the base's byte order in memory".
    - The swap happens at memory boundaries (`load_mem`, `store_mem`, `mem_of`) and in static and global initializers.
    - `EnumType.declared` keeps the base as written, for names and type info; arithmetic uses the native `base`.
    - Atomics on such values, and their use in `"c"` signatures, are refused.
- **Alternatives recorded.** None.
- **Rationale.** Not recorded for choosing native-in-register for enums when endian integers keep their stored bytes. The record is thin: the work log describes the mechanism and its consequences, not the choice.
- **Trade-offs accepted.**
  - Two conventions to keep consistent.
  - Intrinsics on big-endian integers (`count_*`, `reverse_bits`) see stored bits, matching official's inconsistent behaviour.
- **Recorded in.**
  - `crates/vili/src/lower/numconv.rs:10-12`;
  - `m7/report/WORKLOG.md:554-608`;
  - `crates/vili/src/types/table.rs:475-485`;
  - `crates/vili/src/lower.rs:1399-1406`.

## 15. 16-byte vectors as one OIR value type; everything else lane by lane (M7.5)

- **Context.** Before M7.5, every `#simd` operation was lowered to a loop over lanes in memory. M7.5's brief asked for SIMD compatibility while keeping the native-only release architecture and compile latency.
- **Decision.**
  - OIR gained one value type, `V128`, and six instructions on it (`VBin`, `VUn`, `VCmp`, `VSplat`, `VInsert`, `VSelect`), each naming its lane type and count.
  - Lowering uses them only for 16-byte vectors whose operation has one NEON instruction or a short sequence. All other operations, and vectors of other sizes, stay lane loops.
  - Between operations a vector is a memory value, as in official `-o:none`.
  - A vector live across a call is spilled, because Darwin preserves only the low 64 bits of v8–v15.
- **Alternatives recorded.**
  - Keeping lane loops everywhere, the state before M7.5. Its speed was not recorded. The first recorded SIMD benchmark already used `V128` for some operations. It was 3.56× slower than official `-o:none` on saturating addition, which was then still lowered lane by lane.
  - A general vector type for every size: not recorded as considered.
- **Rationale.** One fixed-width type covers the NEON register size with few new instructions, which the interpreter and the Cranelift backend can also implement. Keeping vectors in memory between operations avoided store-forwarding stalls that made an early build 2.6× slower on one kernel (work log). The interpreter and Cranelift implementing all six keeps the three-executor comparison.
- **Trade-offs accepted.**
  - No vector register allocation across operations.
  - Some intrinsics remain lane loops (`docs/SIMD.md` lists which).
  - Vector code is 5–6× slower than official `-o:speed` and Clang `-O2` on the M7.5 kernels.
- **Recorded in.**
  - `docs/NATIVE-BACKEND.md` §13;
  - `docs/SIMD.md`;
  - `m7.5/report/WORKLOG.md`, "SIMD, after the intrinsics".

## 16. `vili test` runs each test in its own process (M7.5)

- **Context.** M7's `vili test` ran every test in one process with no tracking allocator: a panic ended the run, and `ODIN_TEST_FAIL_ON_BAD_MEMORY` checked nothing (M7 report). Upstream's runner uses a thread pool, with signal handlers that recover from a failing test.
- **Decision.** The generated runner forks one process per test. Signal handlers in the child honour `testing.expect_assert` and `expect_signal` with upstream's matching rules, and each test gets upstream's tracking allocator.
- **Alternatives recorded.** None beyond upstream's thread pool, which is noted as not implemented: tests run one at a time.
- **Rationale.** Not recorded beyond the effect: a panic, failed assertion or signal fails one test and the run goes on.
- **Trade-offs accepted.**
  - No parallelism and no timeouts.
  - A test calling `os.exit` ends only its own process, where official's runner exits (found by the M7.5 audit; KNOWN-LIMITATIONS).
- **Recorded in.**
  - `m7.5/report/WORKLOG.md`, "`vili test` runner rework";
  - `crates/vili/src/loader.rs` (`TEST_RUNNER_TEMPLATE`).

---

## Where the record is thin

- **LLVM** (§3) was never evaluated as an alternative design; only its share of the official compiler's time was measured.
- **Unmodified runtime** (§5): no primary record of the rationale (D4).
- **Endian representation split** (§14): rationale not recorded.
- **Slot alignment cap** (§13): only "backends unchanged" is recorded.
- **Process per test** (§16): no rationale recorded beyond the effect.
- **Plan decisions** (D1–D11) are cited by id, but the plan document is not in the repository.
