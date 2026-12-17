package main

// M5.5: a selector on a constant compound literal is a constant (stdlib survey).
import "core:fmt"
P :: struct { lc, lp: u8, pb: i32, s: string }
A :: P{lc = 3, lp = 1, pb = -2, s = "hi"}
B :: P{4, 5, 6, "yo"}
S :: int(A.lc) + int(A.lp)
T :: B.pb * 2
main :: proc() {
	x: [S]int
	fmt.println(len(x), T, A.s, B.s, A.pb, A)
	when A.lc == 3 { fmt.println("when") }
}
