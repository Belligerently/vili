# M5.5 step 4: parser survey over the pinned upstream tree

Date: 2026-12-16. Compiler: the M5.5 working tree (uncommitted). Reference: official Odin dev-2026-12 (`709b1cf`).

## Method

`difftest parse-files` runs Vili's parser alone over every `.odin` file under `third_party/odin/{base,core,vendor,examples,tests}`: 3,347 files, the same set as M5. The parser does no checking.

When the M5.5 survey still rejected a file, the official compiler was asked about it: `odin check FILE -file -no-entry-point`. That shows whether the file is valid grammar (official reports no syntax error) or an intentionally invalid input.

Raw results:
- `m5/results/parser/upstream_tree.txt`: M5;
- `m5.5/results/parser/upstream_tree.txt`: after step 4.

## Results

| | M5 | After step 4 |
|---|---|---|
| Files parsed | 3,229 | **3,343** |
| Files rejected | 118 | **4** |
| Files that parsed in M5 and are now rejected | — | 0 |

The 4 remaining rejections are not valid stand-alone grammar. They are excluded from the compatibility count, as the brief allows for invalid fixtures.

| File | Why it is excluded |
|---|---|
| `base/builtin/builtin.odin` | Pseudo-package that documents the built-in procedures; the official compiler reports a syntax error for it too. |
| `base/intrinsics/intrinsics.odin` | Pseudo-package that documents the intrinsics; the official compiler reports a syntax error for it too. |
| `tests/issues/test_issue_integer_literal_exponent/...` | An intentionally invalid literal (`1e5f`); the official compiler reports a syntax error. |
| `tests/issues/test_issue_ellipsis_type_call/...` | An intentionally invalid program (`Foo(..)`). The official compiler parses it and rejects it in the checker; Vili rejects it in the parser. Both reject the program. |

## What was fixed

The M5 failure counts below add up to 118: the 114 fixed files plus the 4 excluded ones (2 pseudo-packages, 2 invalid inputs).

All fixes are to the compiler. Upstream sources are unmodified.

| Construct | M5 failures | Resolution | Test |
|---|---|---|---|
| Foreign import paths that are constant expressions (`foreign import lib { LIB_PATH, "a" when X else "b" }`) | 39 (vendor bindings; 3 of them `raylib`, whose entries use `when` ternaries) | **Implemented.** Each entry is a constant string expression, evaluated once every package-level name is declared (upstream `check_foreign_import_fullpaths`). | `runtime/093`, `reject/m55_foreign_import_path_not_string` |
| Inline assembly templates (`asm(...) -> ... [...] { ... }`) and `asm { ... }` groups | 34 | **Recognized, then refused.** The parser skips the balanced brackets without validating the contents. The checker reports "inline assembly ('asm') is not supported by Vili yet" when a program reaches the template; an unused template in the main package does not stop the program. | `unsupported/m55_asm_template`, `runtime/099` |
| `#subtype`, `#soa_split` and other field directives | 20 | Fixed in step 3. `#subtype` is implemented; `#soa_split` gives an explicit unsupported diagnostic. | (step 3) |
| Results with inferred types (`-> (sent: int, ok := true)`) | 5 | **Implemented**, including procedure-valued defaults. | `runtime/095`, `reject/m55_inferred_result_overflow` |
| Triple-quoted strings | 6 | Fixed in step 3. | `runtime/088`, `reject/m55_triple_string_*` |
| `switch` as a type name, triple-quoted tags, parenthesized literal types | 2 | Fixed in step 3. | (step 3) |
| Labeled `#reverse for` (`loop: #reverse for ...`) | 1 | **Implemented.** A label before `#unroll` stays an error, as upstream. | `runtime/094` |
| Two-variable interval loops (`for x, i in 1..<4`) | 1 (`examples/demo`) | **Implemented.** `i` is the `int` iteration count. | `runtime/097` |
| `#unroll(N)` | 2 | **Implemented.** The factor is parsed and ignored; it does not change the loop's meaning. | `runtime/097` |
| Lists of constant declarations (`A, B :: 0, 4`) | 1 (`math/fixed`; `stb_truetype` also uses them, behind a foreign import entry) | **Implemented**, package-level and local, with upstream's count diagnostics. | `runtime/096`, `runtime/100`, `reject/m55_*constant_list*` |
| Struct fields given only a type (`struct{int, int}`) | 1 | **Implemented.** They are fields named `_`; the first entry decides for the whole list, as upstream. | `runtime/098`, `reject/m55_unnamed_then_named_fields` |
| `#must_tail` calls | 1 | **Parsed, then refused** ("'#must_tail' calls are not supported by Vili yet"). Vili does not guarantee tail calls. | `unsupported/m55_must_tail` |
| `**x` (`expand_values`) and C-style `*p` | 1 | **Parsed.** `**` is refused as unsupported. `*` is rejected with upstream's error: "Operator '*' is not a valid unary operator in Odin". | `unsupported/m55_expand_values`, `reject/m55_c_deref_operator` |

`unsupported/028_multiple_constant_declaration` asserted that constant lists were unsupported. Its program moved to `runtime/100`, and the test now covers `bit_field` (still unsupported), so the unsupported suite keeps its size.

## Effect on the standard library survey

Re-running the 272-directory survey after step 4 (`m5.5/results/stdlib/survey-step4.tsv`) moved `core:math/fixed` from unsupported to ok. Totals:

| Vili / official | Packages |
|---|---|
| ok / ok | 74 |
| unsupported / ok | 176 |
| error / ok (wrong rejection) | 0 |
| internal error | 0 |
| both reject | 22 |

## Limits

- Inline assembly is recognized by bracket matching, not parsed by its grammar. A malformed template that the official compiler would reject with a syntax error is still rejected by Vili, with the unsupported diagnostic instead, and only if the program reaches it.
- The survey measures parsing only. Whether a file's package can be checked and run is measured by the stdlib survey and the real-world evaluation.
