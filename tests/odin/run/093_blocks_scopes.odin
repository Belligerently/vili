// Tests block statements, variable shadowing in nested scopes, zero-initialised declarations, multi-declarations and `_ = expr`.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

value: i32 = 1

side :: proc() -> i32 {
	value += 1
	printf("side ")
	return value
}

main :: proc() {
	x: i32 = 1
	{
		x := x + 10
		{
			x := x * 2
			printf("innermost x=%d\n", x)
		}
		printf("middle x=%d\n", x)
		x += 1
		printf("middle x after += %d\n", x)
	}
	printf("outer x=%d\n", x)
	{
		x = 5 // assigns the outer variable
	}
	printf("outer x after block assign=%d\n", x)
	// zero values
	a: i8
	b: u64
	c: f32
	d: f64
	e: bool
	f: rune
	g: int
	printf("zeros: %d %llu %f %f %d %d %lld\n", a, b, c, d, e, f, g)
	// multiple declarations
	p, q, r := 1, 2.5, true
	s, t: i16 = -1, 300
	printf("multi: %lld %f %d %d %d\n", p, q, r, s, t)
	u, v: u8
	printf("multi zero: %u %u\n", u, v)
	// discarding results still evaluates them
	_ = side()
	_ = side() + side()
	printf("value=%d\n", value)
	// shadowing a global within a block
	{
		value := 100
		printf("shadowed global=%lld\n", value)
	}
	printf("global=%d\n", value)
	// re-declaration in a loop body creates a fresh variable each iteration
	for i := 0; i < 3; i += 1 {
		fresh: i32
		fresh += i32(i)
		printf("fresh=%d ", fresh)
	}
	printf("\n")
}
