// expect-error: invalid-op
// M5.5 hardening (R-73): two global 'when's that each shadow the other's predeclared name
// have two consistent choices of branches, which is an error (upstream tests/issues
// global_when_cycle_ambiguous). Vili used to take the first in source order.
package main
when size_of(int) == 8 { uint :: u32 }
when size_of(uint) == 8 { int :: i32 }
main :: proc() {}
