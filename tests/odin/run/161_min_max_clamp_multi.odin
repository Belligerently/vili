package main
foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }
f :: proc(alignment: uint) -> uint {
	m := max(alignment, uint(8), 16)
	return m
}
g :: proc(a: uint) -> bool {
	m := max(a, 16)
	return m & (m-1) == 0
}
main :: proc() {
	printf("%d %d\n", i32(f(4)), i32(f(64)))
	printf("%d\n", i32(g(3)))
	k()
}
h :: proc(x, lo, hi: f64) -> f64 { return clamp(x, lo, hi) }
k :: proc() {
	printf("%f %f %f %d\n", h(5, 1, 3), h(-1, 0, 2), min(3.5, 1.25, 2.0), i32(max(1, 9, 4, 7)))
}
