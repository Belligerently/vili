# markdown-preview (`8d17653`, unmodified)

| Stage | Result |
|---|---|
| parses | yes (all packages) |
| checks | test packages: yes. The library root: no. It imports the Metal renderer, which needs Objective-C (`@(objc_class)` in `vendor:darwin/QuartzCore`). |
| compiles | test packages: yes |
| links | test packages: yes, against md4c (compiled by the script) and the repository's prebuilt `pkg/ratex/lib/libmdcore_math.a` (Rust, called through C) |
| executes | test packages: yes |
| tests | all six test packages pass with both compilers (below) |

`m7/scripts/markdown_preview/run_tests.sh COMPILER OUT_DIR` mirrors the project's own
`markdown-core/test.sh`:

| Package | Vili | Official |
|---|---|---|
| text | 3/3 | 3/3 |
| svg | 8/8 | 8/8 |
| formula | 10/10 | 10/10 |
| history | 13/13 | 13/13 |
| document | 160/160 | 160/160 |
| layout | 87/87 | 87/87 |

Every package exits with status 0 under both compilers. The formula package embeds 20 fonts
with `#load`.

Environmental: both compilers split `-extra-linker-flags` at spaces, and this checkout's
path contains one, so the script copies the prebuilt library into its temporary directory.

Not attempted: the app (`build.sh`: `-build-mode:static`, Metal shaders, Xcode). It needs
Objective-C interop, which M7 defers as the brief allows, and a static-library build mode.
