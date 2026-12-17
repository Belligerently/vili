// M5.5 hardening: untyped constants converted to complex and quaternion types (a wrong
// rejection, upstream test equal_proc_dependencies), and the equality of records holding
// complex and quaternion values (an internal error when such a struct was boxed in 'any' or
// compared).
package main
import "core:fmt"
Q :: distinct quaternion128
S2 :: struct { c: complex64, h: complex32, q: quaternion256, n: int }
U2 :: union { complex128, quaternion64, cstring }
W :: struct { u: U2 }
A :: [2]complex128
S :: struct { q: Q, c: complex32, z: complex128 }
U :: union { complex128, quaternion64, cstring }
g_q: Q = 2
g_s := S{3, 4, 5.5}
take :: proc(q: quaternion256) -> complex64 { fmt.println(q); return 7 }
main :: proc() {
	q: Q = 1
	r: quaternion256 = 2.5
	c: complex64 = -3
	s := S{q = 1, c = 2, z = 3}
	s.q = 9
	u: U = quaternion64(1)
	arr := [2]complex128{1, 2}
	fmt.println(q, r, c, s, u, g_q, g_s, take(6), arr)
	h: complex32 = 1.5
	fmt.println(h)

	a, b: S2
	a.c = 1; b.c = 1
	fmt.println(a == b)
	b.h = 2
	fmt.println(a == b, a != b)
	b.h = 0; b.q = -0.0
	fmt.println(a == b)
	w1 := W{quaternion64(1)}
	w2 := W{quaternion64(1)}
	fmt.println(w1 == w2)
	w2.u = quaternion64(2)
	fmt.println(w1 == w2)
	x, y: A
	y[1] = 3
	fmt.println(x == y, a, w1)
}
