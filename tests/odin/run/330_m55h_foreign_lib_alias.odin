// M5.5 hardening (R-72): a foreign block may name an alias of a foreign library, declared
// after the block and through a 'when' (upstream test decl_order).
package main

foreign libc {
	puts :: proc "c" (s: cstring) -> i32 ---
}

when ODIN_OS == .Windows {
	foreign import lib_ "system:kernel32.lib"
} else {
	foreign import lib_ "system:System"
}
libc :: lib_

main :: proc() {
	puts("alias ok")
}
