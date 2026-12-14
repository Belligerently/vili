// expect-unsupported
// Uses a slice of a fixed array.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


sum :: proc(xs: []i64) -> i64 {
	t: i64 = 0
	for x in xs { t += x }
	return t
}

main :: proc() {
	arr := [5]i64{1, 2, 3, 4, 5}
	printf("%lld\n", sum(arr[1:4]))
}
