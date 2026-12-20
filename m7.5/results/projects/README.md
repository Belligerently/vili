# M7.5 real-world projects

The same four projects as M7, at the same pins in `third_party/corpus/`, used unmodified with
the pinned upstream `core:` (dev-2026-12, `709b1cf`) on darwin_arm64. Built with the M7.5
release candidate's `target/release/vili` (native backend). Official: the dev-2026-12 release
binary, `-o:none`.

| Project | M7 | M7.5 | Evidence |
|---|---|---|---|
| ols `d2d09b5` | 1081/1081 tests; LSP responses identical to official in 3/3 sessions | **1081/1081 tests, now with memory checking enforced** (see below); LSP responses identical in 3/3 sessions | `ols-check.txt` (`scripts/project-check.sh ols`) |
| odin-http `5e301be`, `examples/minimal` | HTTP probe identical to official | Unchanged: GET, POST and 20 concurrent requests answered | `odin-http-check.txt` (`scripts/project-check.sh odin-http`) |
| odin-http, `examples/complete`, `readme`, `routing` | not tried | **New: all three build with Vili, and their responses are identical to official's builds** (24 request groups in all) | `odin-http-examples/` (`m7.5/scripts/odin_http_examples.sh`) |
| markdown-preview `8d17653` | 6/6 test packages, 281 tests | 6/6 test packages, 281 tests (160, 10, 13, 87, 8, 3), the same counts as official | `markdown-preview-check.txt`, `markdown-preview-counts.tsv` |
| karl2d `0f9f6a3` | does not check: `matrix`, then Objective-C | Unchanged: `karl2d.odin(7582:9)` `'matrix[4, 4]f32' is not supported by Vili yet`. Its `opentype`, `font_cache` and `log` packages check with Vili and with official. | — |

## Notes

- **ols tests and memory checking.** `scripts/project-check.sh ols` runs the tests with
  `-define:ODIN_TEST_FAIL_ON_BAD_MEMORY=true`, as ols's own build script does. In M7 that
  define checked nothing, because `vili test` had no tracking allocator. In M7.5 each test
  runs with a tracking allocator in its own process, so a leak or bad free fails the test.
  All 1081 still pass.
- **odin-http examples.** The two examples that do not build fail with both compilers:
  - `client`: the same type error at the same position (`client/client.odin(47:50)`).
  - `tcp_echo`: an import path that does not exist in the pinned revision
    (`../../nbio/poly`). Official reports it as a syntax error at 7:1; Vili reports it as
    undeclared at 7:13. This is a diagnostic position and category difference only.
- **The routing example's own defect.** Its `/hello/(%w+)` handler responds twice. With
  either compiler that trips odin-http's assertion "response has already been sent" after
  the response has gone out, and the server stops. The comparison script sends that
  request last; both builds stop at the same assertion.
- **Normalization.** The comparison masks the `date` header and cookie expiry times, both
  from the wall clock, and sorts headers. odin-http keeps headers in a map, whose iteration
  order differs between runs of the same official build (checked: four runs of official's
  `readme` build put `content-type` on two different lines).
- **Not checked:** ols's formatter CLI; performance on large ols workspaces; long-running
  servers; the odin-http `client` package (it needs network access and does not build with
  either compiler).

## Re-run on the final candidate

The files above were recorded with the release candidate before the final audit. After the
audit's fixes, every check was repeated with the final candidate's `target/release/vili`
(2026-12-20, 17:35), with the same results:
- `scripts/project-check.sh ols`: 1081 passed, 0 failed; LSP identical in runs 1–3;
- `scripts/project-check.sh markdown-preview`: all six packages exit 0 with both compilers;
- `scripts/project-check.sh odin-http`: GET 200 ×3, POST 200, 20 concurrent requests all 200;
- `m7.5/scripts/odin_http_examples.sh`: `complete` (8 request groups), `readme` (10) and
  `routing` (6) identical. The two `Trace/BPT trap` lines in its output are the routing
  example's own assertion, in the Vili build and in the official build.

The logs of this re-run are not kept, because they hold local paths. The installed
release archive was checked the same way; see the M7.5 report, section 19.
