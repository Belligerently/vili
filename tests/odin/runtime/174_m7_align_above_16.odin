// M7: `#align(N)` above 16 (22 standard library packages were refused for it; core:compress,
// core:hash/xxhash, core:rexcode). Layout, stack slots (locals, temporaries, by-value
// parameters, recursion), globals, the heap, dynamic arrays, unions and nested fields all
// get the alignment; Vili over-allocates such stack slots and rounds their address up.
package main

import "core:fmt"

Line :: struct #align(64) {
	a: u8,
	b: [3]u32,
}

Big :: struct #align(128) {
	x: i64,
}

Outer :: struct {
	tag: u8,
	l:   Line,
	n:   u16,
}

U :: union { Line, int }

g_line: Line
g_outer := Outer{tag = 3, l = {a = 9, b = {1, 2, 3}}, n = 7}

aligned :: proc(p: rawptr, a: uintptr) -> bool { return uintptr(p) % a == 0 }

make_line :: proc(a: u8) -> Line { return Line{a = a, b = {u32(a), u32(a) * 2, u32(a) * 3}} }

sum :: proc(l: Line) -> u32 {
	l := l
	ok := aligned(&l, 64)
	return l.b[0] + l.b[1] + l.b[2] + u32(l.a) + (ok ? 1000 : 0)
}

deep :: proc(n: int) -> int {
	pad: [3]u8
	l := make_line(u8(n))
	b: Big
	b.x = i64(n)
	r := int(aligned(&l, 64)) + int(aligned(&b, 128)) + int(aligned(&pad, 1))
	if n > 0 { r += deep(n - 1) }
	return r
}

main :: proc() {
	fmt.println(size_of(Line), align_of(Line), size_of(Outer), align_of(Outer), offset_of(Outer, l), offset_of(Outer, n), size_of(U), align_of(U), size_of(Big))
	x: u8 = 1
	l := make_line(4)
	arr: [3]Line
	arr[2] = l
	fmt.println(x, aligned(&l, 64), aligned(&arr[0], 64), aligned(&arr[1], 64), aligned(&g_line, 64), aligned(&g_outer.l, 64))
	fmt.println(l, arr[2].b, g_outer)
	fmt.println(sum(l), sum(make_line(2)))
	fmt.println(deep(5))
	p := new(Line)
	defer free(p)
	p.a = 77
	fmt.println(aligned(p, 64), p^)
	d: [dynamic]Line
	defer delete(d)
	for i in 0..<5 { append(&d, make_line(u8(i))) }
	fmt.println(aligned(&d[0], 64), aligned(&d[3], 64), d[4].b)
	u: U = make_line(6)
	fmt.println(u, aligned(&u, 64))
	o := Outer{tag = 1, l = make_line(8), n = 9}
	fmt.println(aligned(&o.l, 64), o)
	for &it in arr { it.a += 1 }
	fmt.println(arr[0].a, arr[2].a)
}
