// M7: a distinct type of a parametric struct instance matches an `$A/Array($T)` specialization
// (core:odin/doc-format).
package main

import "core:fmt"

Array :: struct($T: typeid) { offset: u32le, length: u32le }
String :: distinct Array(byte)
Names :: distinct String

count :: proc(a: $A/Array($T)) -> (int, typeid) { return int(a.length), T }

main :: proc() {
	s := String{offset = 1, length = 5}
	n := Names{length = 9}
	a := Array(i32){length = 3}
	fmt.println(count(s), count(n), count(a))
}
