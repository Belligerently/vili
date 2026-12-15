package main
foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }
main :: proc() {
	a := [4]i64{10, 20, 30, 40}
	p := ([^]i64)(&a[2])
	k := -2
	printf("%lld %lld %lld\n", p[-1], p[k], p[1])
	p[-2] = 7
	printf("%lld\n", a[0])
}
