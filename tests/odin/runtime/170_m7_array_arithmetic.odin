// M7: array programming. Element-wise + - * / % %% & | ~ &~ and unary - + ~ on fixed
// arrays, enumerated arrays and #simd vectors, nested arrays, scalar broadcast, compound
// assignment through fields, indexes and pointers, and evaluation order of call operands.
// Also '~' on booleans, a bitwise not of the whole width as upstream (so ~true is 254).
package main

import "core:fmt"

Dir :: enum { N, E, S, W }
Flag :: enum { A, B, C }
Flags :: bit_set[Flag]

Body :: struct {
	pos: [2]f32,
	vel: [2]f32,
}

calls := 0

next_vec :: proc(k: int) -> [2]int {
	calls += 1
	fmt.println("next_vec", k, calls)
	return {k, k * 10}
}

operators :: proc() {
	a := [2]int{3, 4}
	b := [2]int{10, 20}
	fmt.println(a + b, a - b, a * b, b / a, b % a, b %% a)
	fmt.println(a * 2, 2 * a, a + 1, 100 - a, -a, +a, ~a)
	fmt.println(a & b, a | b, a ~ b, a &~ b)
	v := [3]f32{1.5, -2, 3}
	s: f32 = 2
	fmt.println(v * s, s * v, v / 2, -v, v + v)
	m := [2][2]int{{1, 2}, {3, 4}}
	fmt.println(m + m, m * 3, -m)
	e := [Dir]int{.N = 1, .E = 2, .S = 3, .W = 4}
	fmt.println(e + e, e * e, -e)
	c := a
	c += b
	c *= 3
	c -= 1
	c /= 2
	fmt.println(c)
	v += 1
	v *= v
	fmt.println(v)
	bb := [3]bool{true, false, true}
	fmt.println(bb & [3]bool{true, true, false}, ~bb, bb ~ true)
	fs := [2]Flags{{.A}, {.B, .C}}
	fmt.println(fs | Flags{.C}, ~fs, fs - Flags{.B})
	h := [2]f16{1.5, 2}
	fmt.println(h + h, -h)
	u := [4]u8{250, 1, 2, 3}
	fmt.println(u + 10, u * 2)
	x := #simd[4]f32{1, 2, 3, 4}
	y := x * 2 + x
	fmt.println(y, -x)
	z := #simd[4]i32{1, 2, 3, 4}
	fmt.println(z + z, z * 3, z & 1)
	w := a + b == [2]int{13, 24}
	fmt.println(w)
	big: [64]i32
	for i in 0..<64 { big[i] = i32(i) }
	big2 := big * big - big
	fmt.println(big2[63], big2[1])
}

bool_bitwise_not :: proc() {
	b := true
	c := false
	nb1 := ~b
	nc1 := ~c
	fmt.println(nb1, nc1, transmute(u8)nb1, transmute(u8)nc1)
	small := [3]bool{true, false, true}
	ns := ~small
	fmt.println(ns, transmute([3]u8)ns)
	big := [32]bool{0 = true, 5 = true}
	nb := ~big
	fmt.println(nb[0], nb[1], transmute(u8)nb[0], transmute(u8)nb[1])
	a := [3]bool{true, false, true}
	r1 := a & [3]bool{true, true, false}
	r2 := a ~ [3]bool{true, true, false}
	fmt.println(transmute([3]u8)r1, transmute([3]u8)r2)
	x := [32]u8{0 = 1}
	nx := ~x
	mx := -x
	fmt.println(nx[0], mx[0])
	f := [32]f32{0 = 1}
	nf := -f
	ff := f * f + 1
	fmt.println(nf[0], ff[0])
	b8s := [2]b8{true, false}
	nb8 := ~b8s
	fmt.println(nb8, transmute([2]u8)nb8)
}

bool_bitwise_not_uses :: proc() {
	b := true
	n := ~b
	fmt.println(n == true, n == false, !n, n && true, n ~ true)
	if ~b { fmt.println("truthy") }
	x: b32 = false
	y := ~x
	fmt.println(y, transmute(u32)y)
	m := map[bool]int{}
	m[n] = 1
	fmt.println(len(m), n in m)
}

places :: proc() {
	body := Body{{1, 2}, {0.5, -1}}
	for _ in 0..<3 {
		body.pos += body.vel * 2
	}
	fmt.println(body.pos)
	grid: [3][2]f32
	for i in 0..<3 {
		grid[i] += [2]f32{f32(i), 1}
		grid[i] *= 3
	}
	fmt.println(grid)
	fmt.println(next_vec(1) + next_vec(2) * next_vec(3))
	p := &body
	p.vel -= 1
	fmt.println(p.vel, -p.vel)
	sv := #simd[4]f32{1, 2, 3, 4}
	sv *= 0.5
	sv += sv
	fmt.println(sv)
	ee := [Dir]f32{.N = 1, .E = 2, .S = 3, .W = 4}
	ee *= ee
	fmt.println(ee)
}

main :: proc() {
	operators()
	bool_bitwise_not()
	bool_bitwise_not_uses()
	places()
}
