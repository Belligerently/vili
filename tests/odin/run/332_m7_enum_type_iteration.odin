// Iterates over the values of an enum type (`for e, i in Enum`). Moved from
// unsupported/021_enum_type_iteration.odin in M7, when Vili began supporting it (that test
// asserted the refusal); the program now also prints the values and indexes.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

Color :: enum { Red, Green }
Odd :: enum i16 { A = -2, B = 40, C = 40, D = 3 }

main :: proc() {
	for c in Color {
		_ = c
	}
	s := 0
	for v, i in Odd {
		printf("%d %d\n", i32(i), i32(v))
		s += int(v) * (i + 1)
	}
	printf("%d\n", i32(s))
}
