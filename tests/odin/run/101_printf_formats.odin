// Tests printf conversion specifiers %d %i %u %x %X %o %ld %lu %lld %llu %c %f %.Nf %e %E %g %G with widths and flags.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	puts   :: proc "c" (s: cstring) -> i32 ---
}

main :: proc() {
	i: i32 = -42
	u: u32 = 3000000000
	l: i64 = -5000000000
	ul: u64 = 15000000000000000000
	printf("[%d] [%i] [%5d] [%-5d] [%05d] [%+d]\n", i, i, i, i, i, -i)
	printf("[%u] [%x] [%X] [%o] [%#x] [%08x]\n", u, u, u, u, u, u)
	printf("[%ld] [%lu] [%lld] [%llu] [%llx]\n", l, ul, l, ul, ul)
	printf("[%c%c%c] [%3c] [%-3c]\n", 'a', 'b', 'c', 'z', 'z')
	f: f64 = 3.14159265358979
	printf("[%f] [%.0f] [%.2f] [%.10f] [%10.3f] [%-10.3f] [%+.1f]\n", f, f, f, f, f, f, f)
	printf("[%e] [%.2e] [%E] [%g] [%G] [%.3g]\n", f, f, f * 1e20, f, f * 1e-10, f)
	g: f64 = 1234567.0
	printf("[%g] [%g] [%g] [%g]\n", g, g * 10, 0.0001, 0.00001)
	small: f32 = 0.1
	printf("[%.10f] [%a]\n", small, 1.0)
	printf("[%%] [%5.1f%%]\n", 99.5)
	printf("neg zero int: [%d] neg: [%.3f] [%e]\n", i32(0), -0.0005, -12345.6789)
	puts("puts adds a newline")
	n := printf("")
	m := printf("12345\n")
	printf("counts: %d %d\n", n, m)
}
