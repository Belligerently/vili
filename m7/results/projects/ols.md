# ols (`d2d09b5`, unmodified)

Built with `ODIN_ROOT=third_party/odin vili build third_party/corpus/ols/src
-collection:src=third_party/corpus/ols/src` (native backend) against the pinned `core:`
(dev-2026-12, `709b1cf`).

| Stage | Result |
|---|---|
| parses | yes |
| checks | yes |
| compiles | yes |
| links | yes |
| executes | yes: serves the Language Server Protocol over stdio |
| functional check | `m7/scripts/ols_lsp/run.sh` (results below) |
| tests | 1081 of 1081 `@(test)` procedures pass under `vili test` (official `odin test`: 1081/1081) |

The functional check drives the Vili build and the official build (`-o:none`) with the same
LSP session (`m7/scripts/ols_lsp/lsp_drive.py`, workspace `m7/scripts/ols_lsp/ws`):

- initialize and didOpen;
- hover on local, `core:` and builtin symbols;
- definition into `core:`;
- completion, signature help, references and document symbols;
- formatting and semantic tokens;
- shutdown and exit.

The normalized responses are byte-identical in 3 of 3 runs
(`m7/results/ols_lsp/{official,vili}_{1,2,3}.json`). The official build's three runs also
agree with each other. Both builds return references and document symbols in varying order
(map iteration), so the driver sorts them before comparing.

The test runner is weaker than official's. `vili test` runs tests one after another and
counts errors logged through `context.logger`. It has no tracking allocator, so
`ODIN_TEST_FAIL_ON_BAD_MEMORY` checks nothing; it also has no per-test panic recovery and no
timeouts. The counts are equal; the checks behind them are not.

Environmental: both builds need `OLS_BUILTIN_FOLDER`, or ols's `builtin` folder next to the
binary.

Not checked: ols's formatter CLI (`odinfmt`); performance on large workspaces; long-running
sessions.

The M7 changes ols needed are listed in `m7/report/WORKLOG.md` ("Dynamic array and map
literals" through "ols builds, serves LSP and passes its test suite").
