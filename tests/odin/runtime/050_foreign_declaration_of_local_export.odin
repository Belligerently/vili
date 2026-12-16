package main

// M5 (found by upstream tests/issues/test_issue_7798): a foreign declaration in a
// procedure body, `foreign _ { ... }`, whose link name is an exported procedure of the
// program calls that procedure. Vili refused `foreign _` in a body ("Undeclared name: _")
// and then emitted the symbol twice (internal error "duplicate symbol").

import "core:fmt"

@(export, link_name = "vili_test_A_link_name")
a_real :: proc() { fmt.println("a_real") }

A :: proc() {
	foreign _ {
		@(link_name = "vili_test_A_link_name")
		a_fake :: proc "odin" () ---
	}
	a_fake()
}

B :: proc() -> int {
	foreign _ {
		@(link_name = "vili_test_B_link_name")
		b_fake :: proc "odin" (x: int) -> int ---
	}
	return b_fake(20)
}

@(export, link_name = "vili_test_B_link_name")
b_real :: proc(x: int) -> int { return x + 1 }

main :: proc() {
	A()
	fmt.println(B())
}
