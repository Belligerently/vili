// M7 (ols src/testing helpers.odin 'start, end := **location.range'): the '**' (expand_values) operator on structs and fixed arrays: in assignments, arguments and returns, one value for one field, the operand evaluated once.
package main

import "core:fmt"

Pos :: struct { line, col: int }
Range :: struct { start, end: Pos }
One :: struct { name: string }
Mixed :: struct { a: u8, s: string, f: f64, r: Range }

pair :: proc(a: Pos, b: Pos) -> int { return a.line + b.col }
three :: proc(x, y, z: f32) -> f32 { return x * 100 + y * 10 + z }

make_range :: proc(n: int) -> Range {
	fmt.println("make_range called")
	return Range{{n, n + 1}, {n + 2, n + 3}}
}

get :: proc() -> (int, int) {
	p := Pos{7, 8}
	return **p
}

main :: proc() {
	r := Range{{1, 2}, {3, 4}}
	start, end := **r
	fmt.println(start, end)
	ptr := &r
	a, b := **ptr^
	fmt.println(a, b)
	fmt.println(pair(**r))
	v := [3]f32{1, 2, 3}
	fmt.println(three(**v))
	x, y, z := **v
	fmt.println(x, y, z)
	o := One{"solo"}
	n := **o
	fmt.println(n)
	m := Mixed{9, "str", 2.5, r}
	p, q, s, t := **m
	fmt.println(p, q, s, t)
	s1, e1 := **make_range(10)
	fmt.println(s1, e1)
	c1, c2 := get()
	fmt.println(c1, c2)
	// Swap through **: values are read before they are assigned.
	r.start, r.end = **Range{r.end, r.start}
	fmt.println(r)
	w := Pos{5, 6}
	w.col, w.line = **w
	fmt.println(w)
}
