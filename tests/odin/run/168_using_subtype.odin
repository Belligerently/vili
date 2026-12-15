package main

foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

A :: struct { x: int }
C :: struct { z: i8, using a: A }
B :: struct { y: int, using c: C }

take :: proc(a: A) -> int { return a.x }
takep :: proc(p: ^A) -> int { p.x += 1; return p.x }
takec :: proc(p: ^C) -> i8 { return p.z }

main :: proc() {
	b: B
	b.x = 5
	b.z = 9
	printf("%lld\n", take(b))
	printf("%lld\n", takep(&b))
	printf("%d\n", i32(takec(&b)))
	p: ^A = &b
	printf("%lld %lld\n", p.x, b.x)
	a: A = b
	printf("%lld\n", a.x)
}
