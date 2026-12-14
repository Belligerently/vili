// Tests evaluation order in compound assignments, conditions, ternaries and returns involving side-effecting calls.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

g: i32 = 10

bump :: proc() -> i32 {
	g += 100
	printf("bump ")
	return 1
}

trace :: proc(tag: i32, v: i32) -> i32 {
	printf("<%d>", tag)
	return v
}

pick :: proc(c: bool) -> i32 {
	return trace(1, 5) if c else trace(2, 6)
}

main :: proc() {
	g = 10
	g = g + bump()
	printf("g = g + bump() -> %d\n", g)
	g = 10
	g = bump() + g
	printf("g = bump() + g -> %d\n", g)
	g = 10
	g += bump()
	printf("g += bump() -> %d\n", g)
	g = 10
	g *= bump() + 1
	printf("g *= bump()+1 -> %d\n", g)
	l: i32 = 3
	l += trace(1, 4) * trace(2, 5)
	printf(" l=%d\n", l)
	printf("pick: %d %d\n", pick(true), pick(false))
	v := trace(1, 1) > 0 ? trace(2, 20) : trace(3, 30)
	printf(" v=%d\n", v)
	w := trace(4, 40) if trace(5, 0) > 0 else trace(6, 60)
	printf(" w=%d\n", w)
	if x := trace(7, 3); x > trace(8, 2) {
		printf(" x=%d\n", x)
	}
	switch trace(9, 2) {
	case trace(10, 1):
		printf(" case1\n")
	case trace(11, 2):
		printf(" case2\n")
	case trace(12, 3):
		printf(" case3\n")
	}
}
