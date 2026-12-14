// expect-unsupported
// Uses an enum type and a switch over it.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


Color :: enum {
	Red,
	Green,
	Blue,
}

main :: proc() {
	c := Color.Green
	switch c {
	case .Red: printf("red\n")
	case .Green: printf("green\n")
	case .Blue: printf("blue\n")
	}
}
