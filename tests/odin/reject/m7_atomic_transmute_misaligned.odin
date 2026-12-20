// expect-error: type-mismatch
// M7 audit: the atomic alignment check looks through transmute, as through cast (upstream Ast_TypeCast).
package main
import "base:intrinsics"
main :: proc() {
	x: [3]u16
	_ = intrinsics.atomic_load(transmute(^u32)&x[1])
}
