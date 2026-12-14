// Tests procedures with interleaved int/float/bool/small-int parameters exceeding register counts, in Odin and "c" conventions.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

interleave :: proc(a: i32, b: f64, c: bool, d: i8, e: f32, f: u16, g: i64, h: f64, i: u8, j: bool, k: f32, l: i16, m: f64, n: u64, o: f32, p: i32, q: f64, r: bool, s: f64, t: u32) -> f64 {
	printf("il: %d %.2f %d %d %.2f %u %lld %.2f %u %d %.2f %d %.2f %llu %.2f %d %.2f %d %.2f %u\n",
		a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p, q, r, s, t)
	total := f64(a) + b + f64(d) + f64(e) + f64(f) + f64(g) + h + f64(i) + f64(k) + f64(l) + m + f64(n) + f64(o) + f64(p) + q + s + f64(t)
	if c { total += 0.5 }
	if j { total += 0.25 }
	if r { total += 0.125 }
	return total
}

c_interleave :: proc "c" (a: f64, b: i8, c: f32, d: u8, e: f64, f: i16, g: f32, h: u16, i: f64, j: i32, k: f32, l: u32, m: f64, n: bool, o: f32, p: i64) -> i64 {
	printf("cil: %.1f %d %.1f %u %.1f %d %.1f %u %.1f %d %.1f %u %.1f %d %.1f %lld\n", a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p)
	return i64(a) + i64(b) + i64(c) + i64(d) + i64(e) + i64(f) + i64(g) + i64(h) + i64(i) + i64(j) + i64(k) + i64(l) + i64(m) + (1 if n else 0) + i64(o) + p
}

bools :: proc(a, b, c, d, e, f, g, h, i, j: bool) -> u32 {
	r: u32 = 0
	if a { r |= 1 }
	if b { r |= 2 }
	if c { r |= 4 }
	if d { r |= 8 }
	if e { r |= 16 }
	if f { r |= 32 }
	if g { r |= 64 }
	if h { r |= 128 }
	if i { r |= 256 }
	if j { r |= 512 }
	return r
}

main :: proc() {
	r := interleave(-1, 1.5, true, -8, 2.25, 65535, -1000000000000, 3.75, 200, false, -0.5, -300, 1e3, 18446744073709551615, 0.125, 2147483647, -2.5, true, 100.0, 4000000000)
	printf("interleave=%.4f\n", r)
	r2 := c_interleave(1.5, -128, 2.5, 255, 3.5, -32768, 4.5, 65535, 5.5, -7, 6.5, 4294967295, 7.5, true, 8.5, -9000000000)
	printf("c_interleave=%lld\n", r2)
	printf("bools=%u %u %u\n", bools(true, false, true, false, true, false, true, false, true, false),
		bools(false, false, false, false, false, false, false, false, false, true), bools(true, true, true, true, true, true, true, true, true, true))
	x: i8 = -3
	y: f32 = 0.75
	z: bool = true
	printf("again=%.4f\n", interleave(i32(x), f64(y), z, x, y, u16(x), i64(x), f64(y), u8(x), !z, -y, i16(x), 2, 3, y * 2, -1, 0.5, z, 0.25, u32(x)))
}
