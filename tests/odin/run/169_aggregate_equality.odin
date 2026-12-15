package main

foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

P :: struct { x, y: int }
S :: struct { name: string, v: f64, p: P }
U :: union { int, string, P }
N :: union #no_nil { f32, i64 }
A :: [3]string
F :: [2]f64

b2i :: proc(b: bool) -> i32 { return 1 if b else 0 }

main :: proc() {
	p1, p2 := P{1, 2}, P{1, 2}
	printf("%d %d\n", b2i(p1 == p2), b2i(p1 != P{1, 3}))
	s1 := S{"ab", 1.5, {1, 2}}
	s2 := S{"a", 1.5, {1, 2}}
	s2.name = "ab"
	printf("%d %d\n", b2i(s1 == s2), b2i(s1 != s2))
	s2.v = 0h7ff8000000000000
	s3 := s2
	printf("nan %d %d\n", b2i(s2 == s3), b2i(s2 != s3))
	u1, u2: U
	printf("nil %d\n", b2i(u1 == u2))
	u1 = "hi"
	u2 = "hi"
	printf("%d\n", b2i(u1 == u2))
	u2 = 5
	printf("%d %d\n", b2i(u1 == u2), b2i(u1 != u2))
	u1 = P{3, 4}
	u2 = P{3, 4}
	printf("%d\n", b2i(u1 == u2))
	n1, n2: N = f32(1), f32(1)
	printf("%d\n", b2i(n1 == n2))
	n2 = i64(1)
	printf("%d\n", b2i(n1 == n2))
	a1 := A{"x", "y", "z"}
	a2 := a1
	printf("%d\n", b2i(a1 == a2))
	a2[2] = "w"
	printf("%d %d\n", b2i(a1 == a2), b2i(a1 != a2))
	f1 := F{0, -0.0}
	f2 := F{-0.0, 0}
	printf("%d\n", b2i(f1 == f2))
	i1 := [4]int{1, 2, 3, 4}
	i2 := [4]int{1, 2, 3, 5}
	printf("%d %d\n", b2i(i1 == i2), b2i(i1 != i2))
}
