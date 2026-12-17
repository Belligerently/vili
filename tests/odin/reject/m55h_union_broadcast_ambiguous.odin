// expect-error: type-mismatch
// M5.5 hardening (R-72): two array variants could hold the broadcast constant.
package main
U :: union { [2]u32, [3]u32 }
main :: proc() {
	u: U = 5
	_ = u
}
