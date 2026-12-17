// expect-error: invalid-op
// M5.5 hardening (R-73): a #no_nil union with one variant, reported at the union
// keyword as upstream.
package main
U :: union #no_nil { int }
main :: proc() { u: U; _ = u }
