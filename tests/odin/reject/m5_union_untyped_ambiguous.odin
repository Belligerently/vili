// expect-error: type-mismatch
// M5: an untyped constant that fits two union variants equally well is ambiguous
// (upstream `convert_to_typed`).
package main
J :: union{i32, u8}
main :: proc() {
	j: J = 5
	_ = j
}
