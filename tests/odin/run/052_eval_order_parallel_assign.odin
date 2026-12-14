// Tests parallel assignment: all right-hand sides evaluated left to right before any store (swaps, rotations, calls).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

g1: i32 = 1
g2: i32 = 2

f :: proc() -> i32 {
	printf("f ")
	g1 += 10
	return g1
}

h :: proc() -> i32 {
	printf("h ")
	g2 *= 3
	return g2 + g1
}

main :: proc() {
	a: i32 = 1
	b: i32 = 2
	a, b = b, a
	printf("swap: a=%d b=%d\n", a, b)
	c: i32 = 3
	a, b, c = b, c, a
	printf("rotate: a=%d b=%d c=%d\n", a, b, c)
	a, b = a + b, a - b
	printf("sum/diff: a=%d b=%d\n", a, b)
	a, b = f(), h()
	printf("calls: a=%d b=%d g1=%d g2=%d\n", a, b, g1, g2)
	g1, g2 = g2, g1
	printf("globals swapped: g1=%d g2=%d\n", g1, g2)
	g1, g2 = h(), f()
	printf("calls into globals: g1=%d g2=%d\n", g1, g2)
	// fibonacci via parallel assignment
	x, y := 0, 1
	for i := 0; i < 20; i += 1 {
		x, y = y, x + y
	}
	printf("fib20=%lld next=%lld\n", x, y)
	// mixed types in one parallel assignment
	p: u8 = 200
	q: f64 = 1.5
	r := true
	p, q, r = p + 100, q * f64(p), !r
	printf("mixed: p=%u q=%f r=%d\n", p, q, r)
	// declaration form
	m, n, o := f(), h(), f()
	printf("decl: %d %d %d\n", m, n, o)
	// discard
	_ = f()
	printf("\n")
}
