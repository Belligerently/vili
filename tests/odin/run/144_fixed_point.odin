// Tests 16.16 fixed-point arithmetic with i32/i64: mul/div with rounding, sqrt, and conversion to/from float.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

Fixed :: i32
FRAC_BITS :: 16
ONE : Fixed : 1 << FRAC_BITS

from_int :: proc(x: i32) -> Fixed { return x << FRAC_BITS }
from_f64 :: proc(x: f64) -> Fixed { return Fixed(x * f64(ONE)) }
to_f64 :: proc(x: Fixed) -> f64 { return f64(x) / f64(ONE) }
fmul :: proc(a, b: Fixed) -> Fixed { return Fixed((i64(a) * i64(b)) >> FRAC_BITS) }
fdiv :: proc(a, b: Fixed) -> Fixed { return Fixed((i64(a) << FRAC_BITS) / i64(b)) }
floor_int :: proc(x: Fixed) -> i32 { return x >> FRAC_BITS }
frac :: proc(x: Fixed) -> Fixed { return x & (ONE - 1) }

fsqrt :: proc(x: Fixed) -> Fixed {
	if x <= 0 { return 0 }
	g := x if x > ONE else ONE
	for i := 0; i < 30; i += 1 {
		g = (g + fdiv(x, g)) >> 1
	}
	return g
}

main :: proc() {
	a := from_f64(3.25)
	b := from_f64(-1.5)
	printf("a=%d (%f) b=%d (%f)\n", a, to_f64(a), b, to_f64(b))
	printf("a+b=%f a-b=%f a*b=%f a/b=%f\n", to_f64(a + b), to_f64(a - b), to_f64(fmul(a, b)), to_f64(fdiv(a, b)))
	printf("floor(b)=%d frac(b)=%f floor(a)=%d frac(a)=%f\n", floor_int(b), to_f64(frac(b)), floor_int(a), to_f64(frac(a)))
	printf("sqrt(2)=%f sqrt(100)=%f sqrt(0.25)=%f\n", to_f64(fsqrt(from_int(2))), to_f64(fsqrt(from_int(100))), to_f64(fsqrt(from_f64(0.25))))
	// compound interest in fixed point: 1000 * 1.05^10
	bal := from_int(1000)
	rate := from_f64(1.05)
	for y := 0; y < 10; y += 1 {
		bal = fmul(bal, rate)
		printf("%d ", floor_int(bal))
	}
	printf("\nfinal=%f\n", to_f64(bal))
	// overflow of the 16.16 range wraps
	big := from_int(30000)
	printf("30000*3 wraps: %d\n", floor_int(big + big + big))
	// reciprocal table
	for d: i32 = 1; d <= 8; d += 1 {
		printf("1/%d=%.5f ", d, to_f64(fdiv(ONE, from_int(d))))
	}
	printf("\n")
}
