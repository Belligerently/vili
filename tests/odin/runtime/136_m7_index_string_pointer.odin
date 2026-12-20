// M7 (odin-http cookie.odin): indexing through a pointer to a string or string16 (upstream type_deref), including a failing bounds check.
package main

import "core:fmt"

f :: proc(s: ^string, w: ^string16) -> (u8, u16, int) {
	i := 1
	for j := len(s) - 1; j >= 0; j -= 1 { fmt.print(rune(s[j])) }
	fmt.println()
	return s[i], w[0], len(w)
}

main :: proc() {
	s := "hello"
	w: string16 = "xy"
	fmt.println(f(&s, &w))
	k := 9
	fmt.println((&s)[k])
}
