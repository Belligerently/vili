// expect-error: branch
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: i32 = 1
	blk: if x > 0 {
		for i := 0; i < 2; i += 1 {
			printf("%lld\n", i)
			continue blk
		}
	}
}
