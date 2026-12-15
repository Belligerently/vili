// expect-error: type-mismatch
package main

fi :: proc(x: int) -> int { return x }
fb :: proc(x: bool) -> bool { return x }
g :: proc{fi, fb}

main :: proc() {
	s := "x"
	_ = g(s)
}
