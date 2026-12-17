// M5.5: `#caller_expression(param)` is the text of that argument (core:testing
// `expect_value` reported the whole call).
package main

import "core:fmt"

show :: proc(a, b: int, whole := #caller_expression, ea := #caller_expression(a), eb := #caller_expression(b)) {
	fmt.println(whole, "|", ea, "|", eb, "=", a + b)
}

main :: proc() {
	x := 2
	show(x * 3, len("abc"))
	show(b = 1, a = x)
}
