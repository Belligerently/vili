# M7 real-world projects

All four projects are pinned in `third_party/corpus/` and were used unmodified, against the
pinned upstream `core:` (dev-2026-12, `709b1cf`) on darwin_arm64.

| Project | Parses | Checks | Compiles | Links | Executes | Tests / functional check |
|---|---|---|---|---|---|---|
| [ols](ols.md) | yes | yes | yes | yes | yes | 1081/1081 tests; LSP responses identical to official in 3/3 runs |
| [odin-http](odin-http.md) (`examples/minimal`) | yes | yes | yes | yes | yes | HTTP probe: all answers identical to official (date masked) |
| [markdown-preview](markdown-preview.md) | yes | test packages only | test packages | test packages | test packages | 6/6 test packages (281 tests) with both compilers; the app needs Objective-C |
| [karl2d](karl2d.md) | yes | no (`matrix`, then Objective-C) | — | — | — | — |

Two projects build unmodified and pass functional checks (ols, odin-http), and a third
passes all of its tests (markdown-preview). The brief asked for at least two.
