// M5.5: entries of `foreign import x { ... }` are constant string expressions (an identifier
// naming a constant, a `when` ternary), as upstream's `check_foreign_import_fullpaths`.
package main

USE_SYSTEM :: true
LIB :: "system:System"

foreign import libc {
	LIB,
	"system:System" when USE_SYSTEM else "other.a",
}

foreign libc {
	abs :: proc "c" (x: i32) -> i32 ---
}

main :: proc() {
	x := abs(-42)
	if x != 42 {
		panic("abs")
	}
	foreign_check()
}

foreign_check :: proc() {
	foreign libc {
		labs :: proc "c" (x: i64) -> i64 ---
	}
	assert(labs(-7) == 7)
}
