// M5.5 hardening (R-72): an implicit selector as a constant argument of a polymorphic record
// in a parameter pattern takes the record parameter's type (upstream test 7708).
package main
import "core:fmt"

Kind :: enum { A, B }
E :: struct($K: Kind, $T: typeid) { x: T }
ea :: proc(e: E(.A, $T)) -> int { return 1 }
eb :: proc(e: E(.B, $T)) -> int { return 2 }
e_group :: proc{ea, eb}

S :: struct($N: string, $T: typeid) { x: T }
sa :: proc(s: S("a", $T)) -> int { return 10 }
sb :: proc(s: S("b", $T)) -> int { return 20 }
s_group :: proc{sa, sb}

main :: proc() {
	a: E(.A, int)
	b: E(.B, f32)
	x: S("a", u8)
	y: S("b", u8)
	fmt.println(ea(a), eb(b), e_group(a), e_group(b), s_group(x), s_group(y))
}
