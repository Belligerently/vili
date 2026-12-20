// M7: `[dynamic; N]T` (fixed-capacity dynamic arrays): layout, len/cap, append/pop/insert/remove through the runtime's procedure groups, indexing, slicing, by-value and by-reference iteration, literals (positional and indexed), parameters and results, globals, raw_data, fmt output via type information.
package main

import "core:fmt"
import "base:intrinsics"

Item :: struct { a: u8, b: i64 }

Holder :: struct {
	tag: u8,
	xs:  [dynamic; 5]int,
	tail: u16,
}

sum :: proc(a: ^[dynamic; 5]int) -> (s: int) {
	for v in a { s += v }
	return
}

generic_len :: proc(a: ^$T/[dynamic; $N]$E) -> int {
	return len(a) * 1000 + N
}

main1 :: proc() {
	a: [dynamic; 5]int
	fmt.println(len(a), cap(a), size_of(a), align_of(a))
	append(&a, 1, 2, 3)
	append(&a, 4)
	fmt.println(len(a), a[0], a[3], sum(&a))
	x := pop(&a)
	fmt.println(x, len(a))
	n := append(&a, 10, 11, 12)
	fmt.println("appended", n, len(a))
	s := a[:]
	fmt.println(s, len(s))
	for v, i in a { fmt.print(i, v, "; ") }
	fmt.println()
	a[1] = 99
	fmt.println(a[1], generic_len(&a))
	b := [dynamic; 4]u8{7, 8}
	fmt.println(len(b), cap(b), b[0], b[1], size_of(b))
	c: [dynamic; 3]Item
	append(&c, Item{1, 2})
	fmt.println(c[0].a, c[0].b, size_of(c), align_of(c), offset_of(Holder, tail), size_of(Holder))
	clear(&a)
	fmt.println(len(a))
	h: Holder
	append(&h.xs, 5)
	fmt.println(h.xs[0], len(h.xs))
	fmt.println(b)
	fmt.printf("%v %T\n", b, b)
	d := [dynamic; 3]int{0 = 5, 2 = 7}
	fmt.println(len(d), d[2])
}

Big :: struct { x: [3]u8 }

make_one :: proc() -> [dynamic; 4]int {
	r: [dynamic; 4]int
	append(&r, 40, 41)
	return r
}

take :: proc(a: [dynamic; 4]int) -> int {
	t := 0
	for v in a { t += v }
	return t + len(a)
}

g_arr: [dynamic; 6]i32
g_lit := [dynamic; 3]string{"a", "b"}

main2 :: proc() {
	z: [dynamic; 0]int
	fmt.println(len(z), cap(z), size_of(z), cap([dynamic; 7]u8))
	m := make_one()
	fmt.println(take(m), make_one()[1], len(make_one()))
	for &v in m { v *= 2 }
	fmt.println(m[0], m[1])
	#reverse for v, i in m { fmt.print(i, v, " ") }
	fmt.println()
	b: [dynamic; 3]Big
	append(&b, Big{{1, 2, 3}})
	append(&b, Big{{4, 5, 6}})
	fmt.println(b[1].x[2], size_of(b), align_of(b))
	p := raw_data(&m)
	fmt.println(p[1])
	append(&g_arr, 7, 8, 9)
	fmt.println(g_arr, len(g_lit), g_lit[1])
	fmt.println(intrinsics.type_is_fixed_capacity_dynamic_array(type_of(m)), intrinsics.type_is_dynamic_array(type_of(m)))
	c := m
	append(&c, 1)
	fmt.println(len(m), len(c))
	ok := append(&c, 2, 3, 4)
	fmt.println("n", ok, len(c))
	_, ok2 := pop_safe(&c)
	fmt.println(ok2, len(c))
	inject_at(&c, 0, 100)
	fmt.println(c)
	ordered_remove(&c, 1)
	unordered_remove(&c, 0)
	fmt.println(c)
	resize(&c, 1)
	fmt.println(c, len(c))
	for i in 0..<10 { if append(&c, i) == 0 { break } }
	fmt.println(c)
	fmt.printf("%#v\n", c)
	idx := 3
	fmt.println(c[idx])
	s := c[1:3]
	fmt.println(s)
}

main :: proc() {
	main1()
	main2()
}
