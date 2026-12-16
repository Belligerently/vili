// expect-error: type-mismatch
// M5: `uintptr` has no signed counterpart for intrinsics.type_integer_to_signed.
package main
import "base:intrinsics"
main :: proc() {
	x := size_of(intrinsics.type_integer_to_signed(uintptr))
	_ = x
}
