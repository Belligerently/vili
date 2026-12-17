// expect-unsupported
// M5.5: `min(T)` of a type Vili cannot order yet is unsupported, not a wrong rejection.
package main

main :: proc() {
	x := min(f16)
	_ = x
}
