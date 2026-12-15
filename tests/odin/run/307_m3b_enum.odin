// M3B: formerly tests/odin/unsupported/009_enum.odin (refused before M3B); now compiled and
// compared with the official compiler.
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
