// `+` and `+=` on bit_sets are union (and `-`/`-=` difference), as upstream; constant and
// run-time forms. Before the M3B fix Vili rejected `+` (found by the RA5 benchmark).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

Flag :: enum u8 { Zero, Neg, Carry, Over }
Flags :: bit_set[Flag; u8]

C :: Flags{.Zero} + Flags{.Carry}

main :: proc() {
	f: Flags
	f += {.Neg}
	f = f + {.Over}
	g := f - {.Neg}
	g -= {.Zero}
	printf("%d %d %d %d\n", i32(transmute(u8)f), i32(transmute(u8)g), i32(transmute(u8)C), .Carry in (C + g) ? 1 : 0)
}
