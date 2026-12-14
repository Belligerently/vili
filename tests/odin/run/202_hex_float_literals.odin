// Hexadecimal float literals (0h bit patterns): infinities, quiet NaN, subnormal, signed zero.
package main
foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }
main :: proc() {
	a: f32 = 0h7f80_0000
	b: f64 = 0hfff0000000000000
	c: f64 = 0h7ff8000000000001
	d: f32 = 0h0000_0001
	e: f64 = -0h0000000000000000
	f: f32 = 0h3dcccccd
	g := 0h400921fb54442d18 * 2
	printf("%a %a %a %a %a %a %a %d %d\n", f64(a), b, c, f64(d), e, f64(f), g, i32(c == c), i32(a > 1))
}
