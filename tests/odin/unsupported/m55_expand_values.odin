// M5.5: the `expand_values` operator `**` is parsed and refused explicitly.
package main
main :: proc() {
	arr := [2]int{1, 2}
	a, b := **arr
	_, _ = a, b
}
