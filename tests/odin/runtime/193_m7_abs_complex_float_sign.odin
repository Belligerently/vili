// M7: abs of complex and quaternion values (runtime abs_complex*/abs_quaternion*), and abs of
// floats clearing the sign bit (-0.0 and negative NaN; Vili kept the sign before M7).
package main

import "core:fmt"
import "core:math"

main :: proc() {
	c := complex(f64(3), -4)
	c2 := complex64(complex(f32(-5), 12))
	q := quaternion(w = 1, x = 2, y = 2, z = 4)
	q2 := quaternion128(quaternion(w = f32(0), x = -3, y = 0, z = 4))
	fmt.println(abs(c), abs(c2), abs(q), abs(q2), type_of(abs(c)) == f64, type_of(abs(c2)) == f32)
	z := -0.0
	n := math.copy_sign(math.nan_f64(), -1)
	f: f32 = -0.0
	fmt.println(abs(z), math.sign_bit(abs(z)), math.sign_bit(abs(n)), math.sign_bit(abs(f)), abs(f64(-2.5)), abs(math.inf_f64(-1)))
}
