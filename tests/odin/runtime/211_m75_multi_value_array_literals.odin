// M7.5 (R-78): a call with several results in an array, #simd, slice, fixed-capacity
// dynamic array or [?] literal gives one element per result (upstream
// tests/internal/test_compound_lit_multi_value).
package main
import "core:fmt"
two :: proc() -> (int, int) { return 1, 2 }
three :: proc() -> (f32, f32, f32) { return 4, 5, 6 }
main :: proc() {
	a := [4]int{two(), two()}
	fmt.println(a)
	b := [?]int{0, two(), 9}
	fmt.println(b, len(b))
	c := []f32{three(), 1}
	fmt.println(c)
	d := [6]f32{three(), three()}
	fmt.println(d)
	other()
}
P :: struct { a: int, b: int }
pp :: proc() -> (P, P) { return {1, 2}, {3, 4} }
other :: proc() {
	// Official dev-2026-12 fails an assertion on a multi-value call in an #soa literal
	// (llvm_backend_const.cpp, `elem_count == soa_count`); not compared here.
	s := [3]P{pp(), {5, 6}}
	fmt.println(s[0], s[1], s[2])
	v := #simd[4]int{two(), 5, 6}
	fmt.println(v)
	f: [dynamic; 6]int = {two(), 3}
	fmt.println(f, len(f))
	e := [?]int{two()}
	fmt.println(e)
}
