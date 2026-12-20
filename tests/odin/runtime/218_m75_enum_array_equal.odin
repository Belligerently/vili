// M7.5: == and != on enumerated arrays (were refused), in generic code, as struct fields,
// and enumerated arrays as map keys (bytewise and element-wise).
package main

import "core:fmt"

Dim :: enum{ C, F }
E :: enum{ A = 1, B, C }

eq :: proc(a, b: $T) -> bool { return a == b }

main :: proc() {
	x := [Dim]int{.C = 1, .F = 2}
	y := [Dim]int{.C = 1, .F = 2}
	z := [Dim]int{.C = 1, .F = 3}
	fmt.println(x == y, x == z, x != z, eq(x, y), eq(x, z))
	p := #partial [E]string{.B = "b"}
	q := #partial [E]string{.B = "b"}
	fmt.println(p == q, p != q, eq(p, q))
	a := [3]f32{1, 2, 3}
	fmt.println(a == [3]f32{1, 2, 3}, eq(a, [3]f32{1, 2, 4}))
	more()
}

S :: struct { tag: [E]string, n: int }

more :: proc() {
	m: map[[Dim]int]string
	defer delete(m)
	m[{.C = 1, .F = 2}] = "one-two"
	m[{.C = 3, .F = 4}] = "three-four"
	k := [Dim]int{.C = 3, .F = 4}
	fmt.println(m[k], len(m), m[{.C = 1, .F = 2}])
	ms: map[[E]string]int
	defer delete(ms)
	ms[{.A = "x", .B = "y", .C = "z"}] = 7
	fmt.println(ms[{.A = "x", .B = "y", .C = "z"}], ms[#partial {.A = "x"}])
	a := S{#partial {.B = "b"}, 1}
	b := S{#partial {.B = "b"}, 1}
	c := S{#partial {.C = "b"}, 1}
	fmt.println(a == b, a == c)
}
