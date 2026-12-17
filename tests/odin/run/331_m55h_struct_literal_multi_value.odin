// M5.5 hardening (R-72): in a positional structure literal, a call with several results
// fills as many fields (upstream test 6853).
package main

foreign import libc "system:System"
foreign libc { printf :: proc "c" (f: cstring, #c_vararg args: ..any) -> i32 --- }

S :: struct { a, b, c, d, e: u64 }
P :: struct { x: f64, y: i32, n: int }

two :: proc(k: u64) -> (u64, u64) { return k, k + 1 }
three :: proc() -> (u64, u64, u64) { return 1, 2, 3 }
mixed :: proc() -> (f64, i32) { return 2.5, -7 }

main :: proc() {
	s0 := S{two(1), 3, 4, 5}
	s1 := S{three(), 4, 5}
	s2 := S{1, two(2), 4, 5}
	s3 := S{two(1), two(3), 5}
	p := P{mixed(), 9}
	printf("%llu %llu %llu %llu %llu\n", s0.a, s0.b, s0.c, s0.d, s0.e)
	printf("%llu %llu %llu %llu %llu\n", s1.a, s1.b, s1.c, s1.d, s1.e)
	printf("%llu %llu %llu %llu %llu\n", s2.a, s2.b, s2.c, s2.d, s2.e)
	printf("%llu %llu %llu %llu %llu\n", s3.a, s3.b, s3.c, s3.d, s3.e)
	printf("%.1f %d %lld\n", p.x, p.y, p.n)
}
