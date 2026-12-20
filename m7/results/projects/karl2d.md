# karl2d (`0f9f6a3`, unmodified)

| Stage | Result |
|---|---|
| parses | yes |
| checks | no |
| compiles / links / executes / tests | not reached |

`vili check third_party/corpus/karl2d/examples/minimal_hello_world` stops at
`karl2d.odin(7582:9)`: `'matrix[4, 4]f32' is not supported by Vili yet`.

On macOS the platform layer (`platform_mac.odin`) imports `vendor:darwin/AppKit`,
`core:sys/darwin/ObjectiveC` and `vendor:darwin/GameController`. Those need Objective-C
interop, which M7 defers as the brief allows. Implementing `matrix` alone would therefore
not make karl2d build on this platform.

Earlier M7 work karl2d motivated (array arithmetic, `#simd` patterns) is listed in
`m7/report/WORKLOG.md`.
