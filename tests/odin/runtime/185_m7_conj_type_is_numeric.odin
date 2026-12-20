// M7: conj of complex and quaternion values (imaginary parts negated, -0 kept) and
// intrinsics.type_is_numeric (enums by base, arrays by element).
package main

import "core:fmt"
import "base:intrinsics"

E :: enum u8 { A }
S :: struct { x: int }

main :: proc() {
	a := complex(1.5, -2.25)
	b: complex32 = complex(f16(3), f16(4))
	c := complex64(complex(f32(-0.0), f32(0)))
	q := quaternion(w = 1, x = 2, y = -3, z = 4)
	q2: quaternion128 = quaternion(real = f32(5), imag = 6, jmag = 7, kmag = 8)
	fmt.println(conj(a), conj(b), conj(c), conj(q), conj(q2), conj(conj(a)) == a)
	fmt.println(intrinsics.type_is_numeric(int), intrinsics.type_is_numeric(E), intrinsics.type_is_numeric([3]f32), intrinsics.type_is_numeric(complex64),
		intrinsics.type_is_numeric(u32be), intrinsics.type_is_numeric(S), intrinsics.type_is_numeric(string), intrinsics.type_is_numeric(bool), intrinsics.type_is_numeric([2][2]E), intrinsics.type_is_numeric([]int))
}
