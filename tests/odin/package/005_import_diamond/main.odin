package main

import "a"
import bb "b"
import "shared"

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	a.touch()
	bb.touch()
	bb.touch()
	printf("%lld %lld %lld\n", shared.count, a.value(), bb.value())
	printf("%lld\n", shared.Limit)
}
