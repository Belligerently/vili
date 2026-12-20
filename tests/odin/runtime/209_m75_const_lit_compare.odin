// M7.5: == and != of constant array literals fold as upstream compare_exact_values_compound_lit
// (issue 7260), including its rule that literals with different element counts compare false.
package main
import "core:fmt"
A :: [2]int
S :: struct { a: int, b: string, t: typeid }
X :: S{1, "x", int}
#assert(A{0 = 0, 1 = 1} == {1 = 1, 0 = 0})
#assert(A{0 = 0, 1 = 1} != {1 = 2, 0 = 0})
#assert(!(A{0 = 0} == {0, 0}))
#assert(!(A{0 = 0} != {0, 0}))
main :: proc() {
	fmt.println(A{1, 2} == {1, 2}, X == {b = "x", a = 1, t = int}, X == {1, "y", int})
}
