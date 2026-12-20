// expect-error: undeclared
// M7: a block constant cannot name the block's variables, even ones declared before it (upstream check_scope_decls).
package main

main :: proc() {
	x := 3
	K :: x + 1
	_ = K
}
