// M3B: formerly tests/odin/unsupported/002_fixed_array.odin (refused before M3B); now compiled and
// compared with the official compiler.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	a: [4]i32
	for i in 0..<4 {
		a[i] = i32(i * i)
	}
	printf("%d\n", a[3])
}
