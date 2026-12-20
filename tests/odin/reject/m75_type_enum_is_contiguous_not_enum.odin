// expect-error: type-mismatch
// M7.5: type_enum_is_contiguous needs an enum type.
package main

import "base:intrinsics"

main :: proc() {
	_ = intrinsics.type_enum_is_contiguous(int)
}
