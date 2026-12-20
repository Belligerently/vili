// M7.5: a ternary of implicit selectors or untyped literals as a procedure-group argument
// (upstream arg_is_deferrable_untyped_expr; tests/core/compress).
package main
import "core:fmt"
L :: enum { A, B, C }
O :: struct { n: int }
f1 :: proc(x: int, l := L.A, o: O = {}) -> L { fmt.println("f1", o.n); return l }
f2 :: proc(x: string, l := L.A) -> L { return l }
f :: proc{f1, f2}
g :: proc(a: $T, l: L) -> L { return l }
main :: proc() {
	for i in 0..<2 {
		fmt.println(f(1, .B if i == 0 else .C, {3} if i == 0 else {4}))
		fmt.println(f("s", .C if i == 0 else .A))
		fmt.println(g(1.5, .A if i == 1 else .B))
	}
}
