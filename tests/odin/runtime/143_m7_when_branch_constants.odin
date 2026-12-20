// M7 (core:nbio impl_posix.odin): the chosen branch of a statement-level `when` collects its constants like a block does (upstream check_collect_entities_from_when_stmt), so a procedure declared in it may be called above its declaration.
package main

import "core:fmt"

USE_NATIVE :: true

run :: proc(n: int) -> int {
	when !USE_NATIVE {
		return emulated(n)
	} else {
		return native(n) + OFFSET

		native :: proc(n: int) -> int {
			return n * SCALE
		}
		SCALE :: 3
		OFFSET :: SCALE * 10
	}
}

emulated :: proc(n: int) -> int { return -n }

main :: proc() {
	when ODIN_OS == .Darwin {
		fmt.println(run(5), greet("vili"))
		greet :: proc(s: string) -> string { return LABEL }
		LABEL :: "darwin"
	} else {
		fmt.println(run(5))
	}
}
