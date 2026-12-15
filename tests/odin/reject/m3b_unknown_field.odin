// expect-error: undeclared
package main

P :: struct { x, y: int }

main :: proc() {
	p := P{1, 2}
	p.z = 3
}
