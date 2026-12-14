// Tests in-range conversions between integers and floats (both directions), negative values, rounding, f32<->f64.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	a: i32 = -7
	b: u32 = 4000000000
	c: i64 = -9007199254740993
	d: u64 = 18446744073709551615
	e: i8 = -128
	f: u8 = 255
	g: i16 = -32768
	h: u16 = 65535
	printf("i32 %d -> f64 %f f32 %f\n", a, f64(a), f32(a))
	printf("u32 %u -> f64 %f f32 %f\n", b, f64(b), f32(b))
	printf("i64 %lld -> f64 %f\n", c, f64(c))
	printf("u64 %llu -> f64 %f f32 %f\n", d, f64(d), f32(d))
	printf("i8 %d -> f64 %f, u8 %u -> f32 %f\n", e, f64(e), f, f32(f))
	printf("i16 %d -> f32 %f, u16 %u -> f64 %f\n", g, f32(g), h, f64(h))
	big: i64 = 16777217
	printf("f32(16777217)=%f f64=%f\n", f32(big), f64(big))

	x: f64 = -2.7
	y: f64 = 2.7
	z: f64 = -0.5
	printf("trunc: i32(-2.7)=%d i32(2.7)=%d i64(-0.5)=%lld i8(-2.7)=%d u8(2.7)=%u\n", i32(x), i32(y), i64(z), i8(x), u8(y))
	w: f64 = 123456789.987
	printf("i64(w)=%lld u32(w)=%u i32(w)=%d\n", i64(w), u32(w), i32(w))
	v: f64 = -1e15
	printf("i64(-1e15)=%lld\n", i64(v))
	u: f64 = 1.8e19
	printf("u64(1.8e19)=%llu\n", u64(u))
	t: f32 = 255.99
	printf("u8(255.99f)=%u i16(t)=%d\n", u8(t), i16(t))
	s: f32 = -32768.9
	printf("i16(-32768.9f)=%d\n", i16(s))

	// f32 <-> f64
	p: f64 = 0.1
	q := f32(p)
	printf("f32(0.1)=%.17g back=%.17g\n", q, f64(q))
	r: f64 = 1e40
	printf("f32(1e40)=%f\n", f32(r))
	k: f64 = 3.4028234663852886e38
	printf("f32(maxf32)=%e\n", f32(k))
	m: f32 = 1.0 / 3.0
	printf("f64(f32 1/3)=%.17g\n", f64(m))

	// loop mixing ints and floats
	acc: f64 = 0
	for i := -5; i <= 5; i += 1 {
		acc += f64(i) * 0.5
		printf("%lld ", i64(acc * 3))
	}
	printf("\n")
	// cast() syntax
	cc := cast(i32)(y * 10)
	dd := cast(f32)cc
	printf("cast: %d %f\n", cc, dd)
}
