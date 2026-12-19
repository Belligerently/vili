// expect-error: syntax
// M6.5: `#no_bounds_check` applies to statements only (upstream
// `parse_check_directive_for_statement`), not to an expression.
package main

main :: proc() {
	a := []int{1, 2, 3}
	i := 1
	x := #no_bounds_check a[i]
	_ = x
}
