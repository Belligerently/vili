package main

// M5 (found by upstream tests/issues/test_issue_5043): an untyped constant assigned to a
// union goes to the variant it is closest to (upstream `check_distance_between_types`):
// its default type, then another type of its family, then a type of another family that
// represents it. Vili chose only the variant its default type names.

import "core:fmt"

MyInt :: distinct int
A :: union{i64, f64}
B :: union{f32, f64}
C :: union{f32, i8}
D :: union{u8, f32}
E :: union{string, cstring}
F :: union{cstring, int}
G :: union{b8, bool}
H :: union{MyInt, i64}
I :: union{rune, f32}
P :: union{^int, i64}

main :: proc() {
	a: A = 5; b: B = 1.5; c: C = 1.5; d: D = 300; e: E = "x"; f: F = "y"; g: G = true; h: H = 7; i: I = 'z'; p: P = 9
	fmt.println(a, b, c, d, e, f, g, h, i, p)
	fmt.println(a.(i64), b.(f64), c.(f32), d.(f32), e.(string), f.(cstring), g.(bool), h.(MyInt), i.(rune), p.(i64))
	k: C = 100
	fmt.println(k.(i8))
}
