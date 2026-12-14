// Tests when range-loop bounds given as calls are evaluated (lower once; observe how often the upper bound is called).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

lo_calls: i32 = 0
hi_calls: i32 = 0

lo :: proc() -> i32 {
	lo_calls += 1
	printf("lo ")
	return 2
}

hi :: proc() -> i32 {
	hi_calls += 1
	printf("hi ")
	return 5
}

limit: i32 = 4

shrink :: proc() -> i32 {
	limit -= 1
	return limit + 3
}

main :: proc() {
	for i in lo()..<hi() { printf("%d ", i) }
	printf("\n")
	for i in lo()..=hi() { printf("%d ", i) }
	printf("\n")
	printf("lo_calls=%d hi_calls=%d\n", lo_calls, hi_calls)
	// an upper bound whose value changes between calls
	n := 0
	for i in 0..<shrink() {
		printf("%d ", i)
		n += 1
	}
	printf("\nn=%lld limit=%d\n", n, limit)
}
