// expect-error: arg-count
// M7: expand_values takes one argument; upstream reports the count at the closing parenthesis.
package main

main :: proc() {
	a := [1]int{1}
	_ = expand_values(a, a)
}
