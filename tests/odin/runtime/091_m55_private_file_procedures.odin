package main

// M5.5: `@(private="file")` procedures of the main package are registered when first
// resolved, after the pass that checks bodies had fixed its bound: they were never checked
// or emitted (an internal error in M5; `core:rexcode/ir/spirv/tablegen`).
import "core:fmt"
main :: proc() {
	fmt.println(gb([]int{1, 2}))
}
@(private="file")
gb :: proc(xs: []int) -> int {
	n := 0
	for x in xs {
		switch x {
		case 1: n += cl(x)
		case:
			b := vn(x)
			n += b == 0 ? b : g1(b)
		}
	}
	return n
}
@(private="file")
cl :: proc(x: int) -> int { return x * 10 }
@(private="file")
vn :: proc(x: int) -> int { return x + 1 }
@(private="file")
g1 :: proc(x: int) -> int { return x * 100 }
