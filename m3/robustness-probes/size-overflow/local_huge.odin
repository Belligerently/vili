package main

main :: proc() {
	x: [1 << 40]u8
	x[3] = 1
}
