// M7.5: bit_sets backed by an array of integers (`bit_set[E; [4]u64]`, more than 128
// bits included) and over 64 bits, operated on in memory; `~` keeps only the bits members
// name (upstream `exact_bit_set_all_set_mask`), at run time as when folded (upstream
// tests/internal/test_bit_set_array). Not here: `for in` over an array-backed set, which
// the official compiler fails on (an LLVM constant assertion); Vili's is checked against
// `in` by crates/vili/tests/cli.rs.
package main

import "core:fmt"

Big :: enum { V0 = 0, V5 = 5, V64 = 64, V127 = 127, V128 = 128, V200 = 200, V255 = 255 }
BS :: bit_set[Big; [4]u64]
Small :: enum u8 { A, B, C, D, E, F, G, H, I, J, K }
B3 :: bit_set[Small; [3]u8]   // 3 bytes: operated on a byte at a time
B2 :: bit_set[Small; [2]u32]  // 8 bytes
Wide :: bit_set[0..<100]      // 16 bytes, no backing type
Gap_E :: enum u8 { A = 0, C = 2, F = 5 }
Gap :: bit_set[Gap_E; u8]

G := BS{.V0, .V255}
C :: BS{.V64, .V200}

Holder :: struct {
	tag: u8,
	set: BS,
}

pass :: proc(s: BS) -> BS {
	return s | {.V128}
}

members :: proc(s: BS) -> (out: [dynamic]Big) {
	for e in Big {
		if e in s {
			append(&out, e)
		}
	}
	return
}

show :: proc(name: string, s: $T) {
	fmt.println(name, ":", s, "card", card(s))
}

show_wide :: proc(name: string, s: Wide) {
	fmt.print(name, ":")
	for e in s {
		fmt.print("", e)
	}
	fmt.println(" card", card(s))
}

main :: proc() {
	n := 3
	vals := [?]Big{.V5, .V127, .V200}
	a := BS{vals[0], vals[n - 2], .V255}
	b := BS{.V127, vals[2]}
	show("a", a)
	show("b", b)
	show("a|b", a | b)
	show("a+b", a + b)
	show("a&b", a & b)
	show("a~b", a ~ b)
	show("a-b", a - b)
	show("a&~b", a &~ b)
	show("~a", ~a)
	show("C", C)
	show("G", G)
	show("pass", pass(a))
	fmt.println(a == b, a != b, a <= a | b, a < a | b, a | b >= b, a | b > a | b, b <= a, a == a)
	fmt.println(.V127 in a, .V64 in a, .V200 not_in a, Big(300) in a, Big(-1) in a)
	ms := members(a | C)
	fmt.println(len(ms), ms[:])
	delete(ms)

	c := a
	c += {.V0}
	c -= {.V5}
	c |= b
	c &~= {.V255}
	c &= ~BS{.V127}
	show("c", c)

	h := Holder{7, a}
	h.set ~= {.V64}
	show("h", h.set)
	fmt.println(h.tag)

	x := transmute(BS)[4]u64{0b1_0010_0001, 1 << 63, 0, 1 << 63} // .V0, .V5, bits 8, 127, 255
	show("x", x)
	fmt.println(transmute([4]u64)(~x))

	s3 := B3{.A, .K}
	s3 |= {Small(n)}
	show("s3", s3)
	show("~s3", ~s3)
	fmt.println(Small.K in s3, Small.J in s3, s3 == B3{.A, .D, .K}, size_of(B3))
	s2 := B2{.B, .J}
	show("s2", s2 - {.B})
	show("~s2", ~s2)

	w := Wide{1, 99, n}
	w2 := Wide{3, 50}
	show_wide("w|w2", w | w2)
	show_wide("~w", ~(w | Wide{}) & Wide{0, 1, 2, 3, 98, 99})
	fmt.println(w2 < w | w2, 99 in w, 100 in w, card(~w))

	g := transmute(Gap)u8(0b1110)
	fmt.println(~g == Gap{.A, .F}, transmute(u8)(~g), transmute(u8)(~Gap{}))
	fmt.printf("%v %w\n", a & b, B3{.B, .C})
}
