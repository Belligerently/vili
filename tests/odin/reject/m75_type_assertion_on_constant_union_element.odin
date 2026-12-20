// expect-error: invalid-op
// M7.5: a union element of a constant aggregate is a constant upstream, and a type
// assertion cannot be applied to a constant. Vili had no such check; it now reads these
// elements at run time (runtime/233) but still refuses the assertion, as upstream does.
package main

import "core:fmt"

U :: union {
	int,
	f32,
}

UA :: [2]U{1, f32(2.5)}

main :: proc() {
	x := UA[0].(int)
	fmt.println(x)
}
