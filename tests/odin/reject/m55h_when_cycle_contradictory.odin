// expect-error: invalid-op
// M5.5 hardening (R-73): no choice of branches is consistent: taken, `int` becomes 4 bytes
// and the first condition is false; not taken, the second is true (upstream tests/issues
// global_when_cycle).
package main
when size_of(int) == 8 { A :: 1 }
when A == 1 { int :: i32 }
main :: proc() {}
