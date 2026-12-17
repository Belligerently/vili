// M5.5 (upstream tests/issues/test_issue_bool_comparison_truthiness): a boolean is true when
// its payload is non-zero; `==`, `!=`, `!` and `switch` test that, not the payload itself.
package main

import "core:fmt"

main :: proc() {
	two: u8 = 2
	one: u8 = 1
	nil_: u8 = 0
	b := transmute(bool)two
	c := transmute(bool)one
	f := transmute(bool)nil_
	fmt.println(b == true, b != true, b == false, b != false, !b, !f)
	fmt.println(b == c, b != c, b == f, b != f)
	arm := 2
	switch b {
	case true:  arm = 1
	case false: arm = 0
	}
	two16: u16 = 2
	two32: u32 = 256
	two64: u64 = 1 << 40
	fmt.println(arm, transmute(b8)two == true, transmute(b16)two16 == true, transmute(b32)two32 == true, transmute(b64)two64 == true)
	fmt.println(!transmute(b32)two32, !transmute(b64)two64)
	if b { fmt.println("if") }
	if !b { fmt.println("not") }
}
