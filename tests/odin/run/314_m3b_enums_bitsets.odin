// M3B: enums (explicit values, backing types, conversions, exhaustive switch) and bit_sets
// (literals, `in`/`not_in`, set operators, subset comparisons, card, ranges).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

Color :: enum { Red, Green, Blue }
Small :: enum u8 { A = 1, B = 4, C = 20 }
Neg :: enum i16 { M = -3, Z, P = 5 }
Colors :: bit_set[Color]
Bits :: bit_set[0..<40]
Mid :: bit_set[10..=17; u16]
Flags :: bit_set[Small; u32]

name :: proc(c: Color) -> int {
	switch c {
	case .Red: return 10
	case .Green: return 20
	case .Blue: return 30
	}
	return -1
}
next :: proc(c: Color) -> Color { return Color((int(c) + 1) % 3) }

main :: proc() {
	c := Color.Green
	printf("%d %d %d %d\n", int(c), name(c), name(next(c)), name(next(next(c))))
	s := Small.C
	n := Neg.Z
	printf("%d %d %d %d\n", u8(s), int(n), i16(Neg.M), size_of(Small))
	printf("%d %d %d\n", c == .Green, c < .Blue, Small.A < Small.B)
	#partial switch s {
	case .A: printf("A\n")
	case: printf("not A\n")
	}

	cs := Colors{.Red, .Blue}
	printf("%d %d %d %d\n", .Red in cs, .Green in cs, .Green not_in cs, card(cs))
	cs2 := cs | {.Green}
	cs3 := cs2 - {.Red}
	cs4 := cs & cs3
	cs5 := cs ~ cs2
	printf("%d %d %d %d\n", card(cs2), card(cs3), card(cs4), card(cs5))
	printf("%d %d %d %d\n", cs <= cs2, cs < cs2, cs2 >= cs, cs == Colors{.Blue, .Red})
	b: Bits
	for i in 0..<40 {
		if i % 3 == 0 { b |= {i} }
	}
	printf("%d %d %d %d %d\n", card(b), 9 in b, 10 in b, 39 in b, size_of(Bits))
	x := 21
	printf("%d\n", x in b)
	m := Mid{10, 12, 17}
	printf("%d %d %d %d %d\n", 12 in m, 13 in m, 17 in m, card(m), size_of(Mid))
	f := Flags{.A, .C}
	printf("%d %d %d %d\n", .C in f, .B in f, card(f), size_of(Flags))
	f &~= {.A}
	printf("%d %d\n", .A in f, card(f))
	empty: Colors
	printf("%d %d\n", card(empty), empty <= cs)
}
