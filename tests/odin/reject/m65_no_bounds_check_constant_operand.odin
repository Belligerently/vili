// expect-error: invalid-op
// M6.5: `#no_bounds_check` does not lift the range check of a constant index into a
// constant operand (upstream `check_index_value`).
package main

import "core:fmt"

main :: proc() {
	#no_bounds_check {
		S :: "abc"
		fmt.println(S[5])
	}
}
