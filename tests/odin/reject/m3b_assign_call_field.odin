// expect-error: not-assignable
package main

P :: struct { x: int }
mk :: proc() -> P { return {} }

main :: proc() {
	mk().x = 3
}
