// expect-error: not-assignable
// M5.5: `&u.(T)` needs an addressable union (or an `any`).
package main

U :: union { int, f32 }
mk :: proc() -> U { return 1 }

main :: proc() {
	q := &mk().(int)
	_ = q
}
