// F1: narrow integer results of `proc "c"` procedures are not extended to 32 bits.
// The C side (repro_c.c, clang -O2) relies on the Apple arm64 rule that the callee
// zero/sign-extends a u8/u16/i8/i16 result.
package main

foreign import c "repro_c.o"
foreign c {
	run_checks :: proc "c" () -> i32 ---
}

@(export)
add_u8 :: proc "c" (a, b: u8) -> u8 { return a + b }

@(export)
add_u16 :: proc "c" (a, b: u16) -> u16 { return a + b }

@(export)
neg_i8 :: proc "c" (a: i8) -> i8 { return -a }

main :: proc() {
	run_checks()
}
