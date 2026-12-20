// expect-error: invalid-op
// M7: `[dynamic; N]T` is not comparable (upstream `is_type_comparable`).
package main

main :: proc() {
	b: [dynamic; 2]int
	c := b == b
	_ = c
}
