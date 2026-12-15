package util

import "inner"

Point :: struct {
	x, y: int,
}

Kind :: enum u8 { A, B = 5, C }

SCALE :: 10

counter := 4

add :: proc(a, b: int) -> int {
	return a + b + helper()
}

helper :: proc() -> int {
	return inner.K + inner.scaled(2)
}

bump :: proc(p: ^Point) {
	p.x += SCALE
}

twice :: proc(x: int) -> int {
	return inner.double(x)
}

origin :: proc() -> Point {
	return Point{inner.K, -inner.K}
}
