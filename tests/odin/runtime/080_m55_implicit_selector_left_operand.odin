package main

// M5.5: an implicit selector on the left of a comparison is checked after the right
// operand (`.Invalid <= kind`, `core:odin/tokenizer`; upstream `right_first`).
import "core:fmt"
K :: enum u8 { Invalid, A, B, COUNT }
V :: [2]f32
P :: struct { x, y: int }
main :: proc() {
	for k in ([]K{.Invalid, .A, .COUNT}) {
		fmt.println(.Invalid <= k && k < .COUNT, .B == k, .A != k)
	}
	p := P{1, 2}
	fmt.println(P{1, 2} == p, {1, 2} == p)
	n := 3
	f := proc(a: int) -> int { return a }
	fmt.println(f(1) + n, n + f(2))
}
