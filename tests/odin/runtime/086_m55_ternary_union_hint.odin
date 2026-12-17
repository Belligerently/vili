package main

// M5.5: a ternary whose branches convert to a union hint takes the hint
// (`core:encoding/cbor`).
import "core:fmt"
Value :: union { i64, f64, string }
conv :: proc(v: u64) -> (Value, bool) {
	return i64(v) if v <= u64(max(i64)) else f64(v), true
}
main :: proc() {
	a, _ := conv(5)
	b, _ := conv(max(u64))
	x: Value = "s" if a == nil else i64(2)
	fmt.println(a, b, x)
}
