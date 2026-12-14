// Tests NaN/inf created by runtime division, comparisons with NaN, negative zero, and float->int edge conversions (observed -o:none).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

zero :: proc() -> f64 { return 0 }
zero32 :: proc() -> f32 { return 0 }

cmp_all :: proc(a, b: f64) {
	printf("< %d <= %d > %d >= %d == %d != %d\n", a < b, a <= b, a > b, a >= b, a == b, a != b)
}

to_ints32 :: proc(x: f32) {
	printf("i8 %d u8 %u i16 %d u16 %u i32 %d u32 %u i64 %lld u64 %llu\n",
		i8(x), u8(x), i16(x), u16(x), i32(x), u32(x), i64(x), u64(x))
}

to_ints :: proc(x: f64) {
	printf("i8 %d u8 %u i16 %d u16 %u i32 %d u32 %u i64 %lld u64 %llu\n",
		i8(x), u8(x), i16(x), u16(x), i32(x), u32(x), i64(x), u64(x))
}

main :: proc() {
	z := zero()
	inf := 1 / z
	ninf := -1 / z
	nan := z / z
	printf("inf=%f ninf=%f isnan=%d\n", inf, ninf, nan != nan)
	printf("inf>1e308 %d ninf<-1e308 %d inf==inf %d inf-inf is nan %d\n", inf > 1e308, ninf < -1e308, inf == inf, (inf - inf) != (inf - inf))
	printf("nan vs 1: "); cmp_all(nan, 1)
	printf("nan vs nan: "); cmp_all(nan, nan)
	printf("1 vs nan: "); cmp_all(1, nan)
	printf("inf vs ninf: "); cmp_all(inf, ninf)
	// NaN propagates through arithmetic
	n2 := nan * 0 + 5
	printf("nan*0+5 is nan %d; inf*0 is nan %d\n", n2 != n2, (inf * 0) != (inf * 0))
	// negative zero
	nz := -z
	printf("nz=%f nz==0 %d 1/nz=%f 1/z=%f\n", nz, nz == 0, 1 / nz, 1 / z)
	nz2 := z * -1
	printf("z*-1=%f -nz=%f nz+0=%f nz-0=%f\n", nz2, -nz, nz + 0, nz - 0)
	// f32 specials and f32<->f64
	z32 := zero32()
	inf32 := 1 / z32
	nan32 := z32 / z32
	printf("inf32=%f nan32!=nan32 %d f64(inf32)==inf %d f32(inf)=%f\n", inf32, nan32 != nan32, f64(inf32) == inf, f32(inf))
	big: f64 = 1e300
	printf("f32(1e300)=%f f32(-1e300)=%f\n", f32(big), f32(-big))
	// overflow and underflow at runtime
	printf("1e300*1e9=%f tiny/1e300=%e\n", big * 1e9, 1e-300 / big)
	// float -> int at the edges (observed -o:none lowering: saturate to 64 bits, then truncate)
	printf("in range: "); to_ints(100.9)
	printf("negative: "); to_ints(-100.9)
	printf("300.0:    "); to_ints(300)
	printf("-1.0:     "); to_ints(-1)
	printf("70000.5:  "); to_ints(70000.5)
	printf("1e20:     "); to_ints(1e20)
	printf("-1e20:    "); to_ints(-1e20)
	printf("2^63:     "); to_ints(9223372036854775808.0)
	printf("2^64:     "); to_ints(18446744073709551616.0)
	printf("inf:      "); to_ints(inf)
	printf("-inf:     "); to_ints(ninf)
	printf("nan:      "); to_ints(nan)
	printf("-0.0:     "); to_ints(nz)
	printf("4e9:      "); to_ints(4000000000.0)
	printf("-3e9:     "); to_ints(-3000000000.0)
	// the same edges starting from f32
	printf("f32 300:  "); to_ints32(300)
	printf("f32 -1:   "); to_ints32(-1)
	printf("f32 7e4:  "); to_ints32(70000.5)
	printf("f32 4e9:  "); to_ints32(4000000000.0)
	printf("f32 -3e9: "); to_ints32(-3000000000.0)
	printf("f32 1e20: "); to_ints32(1e20)
	printf("f32 -1e20:"); to_ints32(-1e20)
	printf("f32 inf:  "); to_ints32(inf32)
	printf("f32 nan:  "); to_ints32(nan32)
}
