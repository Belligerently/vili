package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	strlen :: proc "c" (s: cstring) -> uint ---
}

Op :: proc(a, b: int) -> int
Cop :: proc "c" (s: cstring) -> uint

add :: proc(a, b: int) -> int { return a + b }
mul :: proc(a, b: int) -> int { return a * b }

apply :: proc(f: Op, a, b: int) -> int { return f(a, b) }

scaled :: proc(x: int, k := 10, bias: int = 1) -> int { return x * k + bias }

sum :: proc(base: int, xs: ..int) -> int {
	s := base
	for x in xs { s += x }
	return s
}

Pair :: struct { a, b: int }
two :: proc(x: int) -> (int, int) { return x, x + 1 }
mk :: proc(x: int) -> Pair { return Pair{x, -x} }

Table :: struct { op: Op, name: cstring }

main :: proc() {
	f: Op = add
	printf("%d %d\n", i32(f(2, 3)), i32(apply(mul, 4, 5)))
	f = mul
	printf("%d\n", i32(f(6, 7)))
	g := add
	printf("%d\n", i32(g(1, 1)))
	sq :: proc(x: int) -> int { return x * x }
	printf("%d\n", i32(apply(proc(a, b: int) -> int { return sq(a) - b }, 5, 3)))
	printf("%d %d %d %d\n", i32(scaled(3)), i32(scaled(3, 2)), i32(scaled(3, bias = 7)), i32(scaled(k = 4, x = 2)))
	printf("%d %d %d\n", i32(sum(1)), i32(sum(1, 2, 3, 4)), i32(sum(0, ..[]int{5, 6})))
	c: Cop = strlen
	printf("%d\n", i32(c("hellope")))
	t := [2]Table{{add, "add"}, {mul, "mul"}}
	for e in t { printf("%s=%d ", e.name, i32(e.op(3, 4))) }
	printf("\n")
	h: proc(int) -> (int, int) = two
	p, q := h(8)
	m: proc(int) -> Pair = mk
	r := m(5)
	printf("%d %d %d %d\n", i32(p), i32(q), i32(r.a), i32(r.b))
	n: Op
	printf("%d %d\n", i32(n == nil), i32(f != nil))
	K :: 3
	inner :: proc() -> int { return K * 2 }
	printf("%d\n", i32(inner()))
}
