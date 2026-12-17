// M5.5: an instance parameter type sees only the polymorphic names declared before it
// (core:testing `expect_value :: proc(t: ^T, value, expected: $T)`).
package main

import "core:fmt"

T :: struct { x: int }

f :: proc(t: ^T, value, expected: $T) -> bool {
	return t.x == 1 && value == expected
}

g :: proc(a: $T, b: T) -> T { return a + b }

main :: proc() {
	t := T{1}
	fmt.println(f(&t, 3, 3), f(&t, "a", "b"), g(1, 2), g(1.5, 2))
}
