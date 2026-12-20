// M7 (ols core:encoding/cbor '_encode_uint(e.writer, _int_to_uint(i))'): a call with several results as a later argument, for plain procedures and procedure groups.
package main

import "core:fmt"

M :: enum { Pos, Neg }

split :: proc(v: $T) -> (u: u64, m: M) {
	if v < 0 { return u64(-v), .Neg }
	return u64(v), .Pos
}

f :: proc(tag: string, v: u64, m: M = .Pos) -> string {
	return fmt.tprint(tag, v, m)
}
g8 :: proc(tag: string, v: u8, m: M = .Pos) -> string { return "u8" }
g64 :: proc(tag: string, v: u64, m: M = .Pos) -> string { return fmt.tprint("u64", tag, v, m) }
g :: proc { g8, g64 }

three :: proc() -> (int, int, int) { return 1, 2, 3 }
sum4 :: proc(a, b, c, d: int) -> int { return a*1000 + b*100 + c*10 + d }

main :: proc() {
	fmt.println(f("a", split(-5)))
	fmt.println(g("b", split(7)))
	fmt.println(sum4(9, three()))
}
