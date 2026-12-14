// Tests exit(N) called deep inside nested procedures and loops; status 255 and output before it.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	exit   :: proc "c" (code: i32) ---
}

level3 :: proc(n: i32) {
	printf("level3 n=%d\n", n)
	if n == 3 {
		printf("exiting with 255\n")
		exit(255)
	}
}

level2 :: proc(n: i32) {
	for i: i32 = 0; i <= n; i += 1 {
		level3(i)
	}
}

level1 :: proc() -> i32 {
	for {
		level2(10)
	}
}

main :: proc() {
	printf("start\n")
	r := level1()
	printf("never %d\n", r)
}
