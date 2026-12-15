// expect-error: invalid-op
package main

E :: enum u8 { A = 1, B = 40 }
S :: bit_set[E; u32]

main :: proc() {
	s: S
	_ = s
}
