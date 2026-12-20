// M7 (found by the stdlib survey once `#align(64)` was supported): three wrong rejections.
// A non-constant untyped shift amount takes the shifted operand's type (core:compress/lzma
// `x >> (0 if c else 1)`); an untyped compound literal argument of a procedure group is
// matched against each member (core:archive `extract_current(it, to, {password = ..})`); a
// struct literal may name fields of a `using` bit_field field (core:rexcode `Instruction{
// length = ..}`). Also an untyped shift in an `any` context (`fmt.println(1 << n)`).
// Official drops `using` bit_field fields from constant struct literals (M7 worklog), so the
// literal values here are not constants.
package main

import "core:fmt"

Opts :: struct { password: string, limit: int }

to_w :: proc(x: int, o := Opts{}) -> string { return fmt.tprint("w", x, o.password, o.limit) }
to_s :: proc(x: string, o := Opts{}) -> string { return fmt.tprint("s", x, o.password, o.limit) }
grp :: proc{to_w, to_s}

Inst :: struct #align(16) {
	mnemonic: u16,
	using _: bit_field u16 {
		cond:   u8 | 4,
		length: u8 | 6,
		mode:   u8 | 2,
	},
	tag: u8,
}

main :: proc() {
	n := 37
	c := n > 3
	w := u64(37)
	fmt.println(w >> (1 if c else 2), w << (0 if !c else 3), u8(200) >> (1 if c else 0), 1 << (2 if c else 1))
	fmt.println(grp(1, {password = "pw"}), grp("a", {limit = 5}), grp(2))
	len := 9
	i := Inst{mnemonic = 7, length = u8(len), mode = 1, tag = 4}
	fmt.println(i, i.length, i.cond, transmute([16]u8)i, size_of(Inst))
	fifteen := u8(15)
	j := Inst{cond = fifteen}
	fmt.println(j.cond, j.length)
	k: uint = 3
	fmt.println(1 << k, (2 if c else 1) << k)
}
