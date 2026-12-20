// M7 (ols via core:encoding/json assign_float): complex() and quaternion() builtins, and run-time f16, complex and quaternion arithmetic as upstream lb_emit_arith (per component; complex '/' and quaternion '*' '/' through the runtime; f16 in f32, rounded per operation).
package main

import "core:fmt"

Cplx :: distinct complex64

assign :: proc(dst: any, f: $T) -> bool {
	switch &d in dst {
	case complex32:  d = complex(f16(f), 0)
	case complex64:  d = complex(f32(f), 0)
	case complex128: d = complex(f64(f), 0)
	case quaternion64:  d = quaternion(w=f16(f), x=0, y=0, z=0)
	case quaternion128: d = quaternion(w=f32(f), x=0, y=0, z=0)
	case quaternion256: d = quaternion(w=f64(f), x=0, y=0, z=0)
	case: return false
	}
	return true
}

main :: proc() {
	a := complex(1.5, -2)
	b: complex64 = complex(3, 4)
	r, i := f32(0.25), f32(8)
	c := complex(r, i)
	d: Cplx = complex(r, 1)
	fmt.println(a, b, c, d, real(c), imag(c))
	fmt.println(typeid_of(type_of(a)), typeid_of(type_of(c)), typeid_of(type_of(d)))
	q := quaternion(w = 1, x = 2, y = 3, z = 4)
	q2 := quaternion(real = f32(1), imag = 2, jmag = 3, kmag = 4)
	h := f16(0.5)
	q3 := quaternion(x = h, w = 9, z = 1, y = -1)
	fmt.println(q, q2, q3, real(q3), imag(q3), jmag(q3), kmag(q3))
	fmt.println(typeid_of(type_of(q)), typeid_of(type_of(q2)), typeid_of(type_of(q3)))
	k := complex(f32(1), 2)
	fmt.println(typeid_of(type_of(k)))
	c32: complex32
	q128: quaternion128
	c128: complex128
	fmt.println(assign(c32, 2.5), assign(q128, 7), assign(c128, -1), c32, q128, c128)
	n := 0
	next :: proc(n: ^int) -> f64 { n^ += 1; return f64(n^) }
	e := complex(next(&n), next(&n) * 10)
	fmt.println(e)
	// arithmetic
	fmt.println(b * c, b + c, b - c, b / c, a + complex(1, 1), a * 2, 2 / a, -a, -d, d * d, d == d, c != b)
	x := complex(f16(1.5), f16(-0.25))
	y := complex(f16(3), f16(2.125))
	fmt.println(x * y, x + y, x - y, x / y, -x, x == y)
	q4 := quaternion(w = f32(1), x = 2, y = -3, z = 0.5)
	q5 := quaternion(w = f32(-2), x = 0.25, y = 1, z = 4)
	fmt.println(q4 * q5, q5 * q4, q4 / q5, q4 + q5, q4 - q5, -q4, q4 * 2, q4 == q5)
	q6 := quaternion(w = f64(1), x = 1, y = 1, z = 1)
	q7 := quaternion(w = f16(0.5), x = 1, y = 2, z = 3)
	fmt.println(q6 * q6, q6 / quaternion(w = f64(2), x = 0, y = 0, z = 0), q7 * q7, q7 / q7, q7 + q7)
	hh := f16(1.5)
	gg := f16(0.1)
	fmt.println(hh + gg, hh * gg, hh / gg, hh - gg, -hh, hh < gg, hh > gg, hh == hh, gg * gg * gg)
	acc := complex64(0)
	for j in 0..<5 {
		acc += complex(f32(j), 1)
		acc *= complex(f32(0.5), f32(0.5))
	}
	acc /= 3
	acc -= 1
	fmt.println(acc)
	z0 := complex(0.0, 0.0)
	fmt.println(-z0, 1 / z0)
	le := f16le(2.5)
	fmt.println(le * le, le + 1)
}
