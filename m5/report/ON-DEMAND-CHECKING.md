# On-demand library checking and complete semantic checking (M5 review)

This review answers M5 brief §4: how Vili checks library code today, what that means for
users, and how Vili could offer complete semantic checking while keeping its compile-time
advantage.

## 1. What Vili does today

`ProgramInfo::library` (`crates/vili/src/check/mod.rs`) marks each package whose
directory lies under the Odin root (`base:`, `core:`, `vendor:`) as a *library package*.

**User packages are checked completely.** Every package-level declaration is resolved
(`check/decl.rs`, pass 2), and every non-polymorphic procedure body is checked (pass 3),
whether or not anything reaches it.

**Library packages are checked on demand.**
- Every file of every imported package is still lexed and parsed. A syntax error anywhere
  is reported, and every file's `#+build` tags and file-scope `when` blocks are evaluated.
- A library declaration is resolved only when checked code refers to it.
- A library procedure body is checked only when the procedure is reached (`reach_proc`).
  Reachable means from `main`, from global initializers, or from `@(init)`, `@(fini)`,
  `@(export)`, `@(require)` and the runtime procedures the compiler itself calls.
- The bodies checked are therefore exactly the procedures that are emitted, which is the
  minimum dependency set.

**What upstream does.** The official compiler (dev-2026-12) checks every declaration and
every non-polymorphic procedure body of every imported package. Only then does it compute
the minimum dependency set, which drives code generation only
(`checker.cpp: check_procedure_bodies`, then `generate_minimum_dependency_set`).

## 2. Consequences

| Situation | Official | Vili |
|---|---|---|
| A type error in a library procedure the program never reaches | Rejected | Accepted (the procedure is neither checked nor emitted) |
| Errors in reached library code | Reported | Reported |
| Errors in user code, reached or not | Reported | Reported |
| Unsupported feature in unreached library code | Not applicable | Accepted: no diagnostic, because nothing is generated for it |
| Unsupported feature in reached library code | Not applicable | An explicit `[unsupported]` diagnostic; no approximate code |
| `odin check` of a library package itself (e.g. `odin check core/fmt`) | Checks everything | Only the declarations reached from the package's own roots |

**Correctness of generated code.** On-demand checking cannot change the meaning of a valid
program. Every procedure Vili emits has been fully checked. Unreached declarations
contribute nothing to the executable in either compiler.

**Where the difference shows.** It affects only programs whose libraries contain errors
or unsupported features in code they never use:
- Vili accepts some programs the official compiler rejects. For the pinned, unmodified
  standard library, which the official compiler accepts in full, this does not arise.
- Vili may compile programs whose libraries contain features it does not yet implement,
  as long as those features are never reached. This is why `core:fmt` compiles although,
  for example, `reflect`'s matrix and `#soa` procedures are not supported.

**What a user needs to know.** `vili check` is complete for the user's own packages and
on-demand for the standard library. It is not a substitute for `odin check` when
validating library code.

## 3. How Vili can offer complete checking without losing its speed

The cost of complete checking is the bodies of unreached library procedures. That is most
of `core:` for a typical program: the fmt hello world reaches only a small fraction of the
roughly 30 packages it imports. These options, ordered by cost and value, keep the default
fast path while making complete checking available.

1. **An explicit complete mode** (`vili check --complete`, later also accepted by
   `build`).
   - It resolves every declaration and checks every non-polymorphic procedure body of every
     loaded package, as upstream does, with no code generation for unreached code.
   - It reuses the existing passes by marking every package as non-library.
   - The default stays on-demand, and its documentation says exactly what it skips.
   - This is the immediate step. It needs every construct used anywhere in the imported
     standard library to be at least checkable, so the remaining unsupported constructs
     become a measurable compatibility list.
2. **Checking unreached code off the critical path.**
   - Complete checking of unreached bodies is independent of code generation for reached
     ones, so it can run on other cores while the native backend emits and the linker links.
   - `build` reports its diagnostics before exiting, with a non-zero status on error.
   - Wall-clock cost stays near today's on an 8-core machine. Total CPU work and peak
     memory still grow, and must be measured.
3. **Caching checked library packages (M7, with the per-package object cache).**
   - The standard library is pinned and rarely changes, so the result of completely
     checking a package can be stored and reused. That result is its diagnostics plus a
     fingerprint of its exported interface.
   - The key is the package's source hash, the toolchain version, the build configuration
     (`ODIN_OS`/`ODIN_ARCH`/`-define` values) and its dependencies' fingerprints.
   - After the first build, complete checking of an unchanged standard library costs one
     cache lookup per package. User packages, which change, are checked completely anyway.
4. **Parallel checking of independent declaration groups** (upstream's model, M7).
   - This reduces the cost of options 1 and 3 on a cold cache.

**Recommendation.**
- Add option 1 in M5.5 or M6 as a correctness tool, alongside the differential suites, and
  use it to measure how much of the standard library Vili can check.
- Defer options 2–4 to the incremental-compilation milestone (M7), where the cache and
  scheduler are being built anyway.
- Keep on-demand checking as the documented default until complete checking costs less
  than a few percent of a typical build.

## 4. Status in M5

- No change to the checking model in M5: this review found no case in which on-demand
  checking produced wrong code.
- The difference is documented in the M5 report and in `README.md`.
- Recorded as an M5.5 backlog item (complete-checking mode).

**Correction (M5 step 7, 2026-12-16).** The implementation marked every package under the Odin root as a library package, including the initial package, not only `base:`, `core:` and `vendor:` as described above. It now matches this description: the initial package is never a library package and is checked completely wherever it lies. The last row of the table changes accordingly: `vili check core/fmt` checks all of `core:fmt`'s own declarations (its imports stay on demand). Regression test: `crates/vili/tests/init_package.rs`.
