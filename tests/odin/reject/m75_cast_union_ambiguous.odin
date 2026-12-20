// expect-error: type-mismatch
// M7.5: an untyped constant cast to a union with several variants it fits is ambiguous.
package main
import "core:fmt"
U :: union { u64, i32 }
main :: proc() {
	z := U(2)
	fmt.println(z)
}
