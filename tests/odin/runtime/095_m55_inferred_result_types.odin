// M5.5: named results with inferred types (`-> (sent: int, ok := true)`, `core:nbio`), including
// a procedure-valued default.
package main

import "core:fmt"

default_filter :: proc(x: int) -> bool { return x > 1 }

send :: proc(n: int) -> (sent: int, ok := true) {
	if n < 0 {
		ok = false
		return
	}
	sent = n * 2
	return
}

scale :: proc() -> (f := 1.5, s := "hi", r := 'x') {
	return
}

result_filter :: proc() -> (filter := default_filter) {
	return
}

main :: proc() {
	a, b := send(4)
	c, d := send(-1)
	fmt.println(a, b, c, d)
	f, s, r := scale()
	fmt.println(f, s, r, type_of(f) == f64, type_of(r) == rune)
	fmt.println(result_filter()(3))
}
