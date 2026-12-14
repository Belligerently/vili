// Tests left-to-right evaluation of binary operator operands that are calls with side effects.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

counter: i32 = 0

t :: proc(tag: i32, v: i32) -> i32 {
	counter += 1
	printf("[%d:%d]", tag, counter)
	return v
}

next :: proc() -> i32 {
	counter += 1
	return counter
}

tf :: proc(tag: i32, v: f64) -> f64 {
	printf("[f%d]", tag)
	return v
}

main :: proc() {
	r := t(1, 10) + t(2, 20) * t(3, 30)
	printf(" r=%d\n", r)
	r = (t(1, 100) - t(2, 1)) - t(3, 2)
	printf(" r=%d\n", r)
	r = t(1, 7) / t(2, 2) % t(3, 2)
	printf(" r=%d\n", r)
	b := t(1, 1) < t(2, 2) == (t(3, 3) > t(4, 4))
	printf(" b=%d\n", b)
	r = t(1, 0xF0) & t(2, 0x3C) | t(3, 1) ~ t(4, 2)
	printf(" r=%d\n", r)
	counter = 0
	r = next() - next() * 10 + next() * 100
	printf("next: r=%d\n", r)
	counter = 0
	d := next() - next()
	printf("diff=%d\n", d)
	f := tf(1, 1.5) * tf(2, 2) - tf(3, 0.25)
	printf(" f=%f\n", f)
	// nested calls as operands
	r = t(t(1, 5), 1) + t(t(2, 6), 2)
	printf(" r=%d\n", r)
	// unary and comparison chains
	r = -t(1, 3) + ~t(2, 0)
	printf(" r=%d\n", r)
	// global read after mutating call on the left vs right
	counter = 50
	x := next() + counter
	counter = 50
	y := counter + next()
	printf("x=%d y=%d\n", x, y)
}
