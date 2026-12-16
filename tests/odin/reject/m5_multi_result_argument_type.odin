// expect-error: type-mismatch
// M5: one result of a call with several results passed as an argument converts like a
// typed value: an i32 result does not convert to an i64 parameter.
package main
triple :: proc() -> (i32, f32, bool) { return 7, 1.5, true }
add3 :: proc(a: i64, b: f64, c: bool) -> f64 { return f64(a) + b }
main :: proc() {
	_ = add3(triple())
}
