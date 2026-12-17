// M5.5 (upstream tests/core/strings under vili test): in `value, expected: $T`, `T` is
// bound by `value`; `expected` need only convert to it.
package main

import "core:fmt"

same :: proc(value, expected: $T) -> bool { return value == expected }

main :: proc() {
	s := "Hi"
	c := cstring("Hi")
	x: int = 3
	p := &x
	fmt.println(same(raw_data(s), (^byte)(raw_data(s))), same(rawptr(p), p), same(([^]int)(p), p))
	_ = c
}
