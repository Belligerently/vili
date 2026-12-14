// expect-error: undeclared
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	outer: for i := 0; i < 3; i += 1 {
		for j := 0; j < 3; j += 1 {
			if j == 1 { continue inner }
			printf("%lld %lld\n", i, j)
		}
	}
}
