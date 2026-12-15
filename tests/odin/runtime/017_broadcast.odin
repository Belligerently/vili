// Array programming: a scalar assigned to [N]T, nested arrays, #simd vectors, unions,
// structs, parameters and intrinsic operands is broadcast to every element.
package main

import "base:intrinsics"
import "base:runtime"

Shape :: union { int, f32 }
P :: struct { x, y: i16 }

pr :: proc(n: int) { runtime.print_int(n); runtime.print_string(" ") }

take :: proc(a: [3]f32) -> f32 { return a[0] + a[1] + a[2] }

main :: proc() {
	a: [4]int = 3
	pr(a[0] + a[3])
	b: [5][3]u8 = 7
	pr(int(b[4][2]) + int(b[0][0]))
	n := 11
	c: [37]int = n
	s := 0
	for x in c { s += x }
	pr(s)
	v: #simd[4]i32 = 5
	pr(int(intrinsics.simd_extract(v, 3)))
	m := intrinsics.simd_lanes_eq(v, 5)
	pr(int(intrinsics.simd_extract(m, 2)))
	w := intrinsics.simd_add(v, 2)
	pr(int(intrinsics.simd_extract(w, 0)) * 4)
	u: [2]Shape = 4
	pr(u[1].(int))
	ps: [3]P = P{1, 2}
	pr(int(ps[2].y))
	pr(int(take(1.5)))
	z: [3]rawptr = nil
	pr(int(uintptr(z[1])))
	e: [0]int = 9
	pr(len(e))
	runtime.print_string("\n")
}
