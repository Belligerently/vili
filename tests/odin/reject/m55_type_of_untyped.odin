// expect-error: invalid-op
// M5.5: type_of of an untyped operand (a comparison) cannot be determined upstream.
package main

import "core:fmt"

main :: proc() {
	x, y := 1, 2
	fmt.println(size_of(type_of(x == y)))
}
