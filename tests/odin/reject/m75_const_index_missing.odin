// expect-error: invalid-op
// M7.5: a constant array literal without that element cannot be indexed as a constant
// (upstream get_constant_field_single).
package main
import "core:fmt"
B :: [4]int{0 = 5, 2 = 7}
main :: proc() {
	fmt.println(B[1])
}
