// M7 (ols core:odin/tokenizer is_operator): enum ranges in 'case' ('..=' and '..<'), with gaps in the enum's values and signed backing types; every value in a range counts as handled.
package main

import "core:fmt"

K :: enum u8 { A, B, C, D, E, F = 200, G }
S :: enum i8 { M = -3, N = -1, O = 2 }

cls :: proc(k: K) -> string {
	switch k {
	case .A ..= .C: return "low"
	case .D ..< .F: return "mid"
	case .F, .G: return "high"
	}
	return "?"
}

sgn :: proc(s: S) -> int {
	#partial switch s {
	case .M ..= .N: return -1
	}
	return 1
}

main :: proc() {
	for k in K {
		fmt.print(cls(k), "")
	}
	fmt.println()
	fmt.println(sgn(.M), sgn(.N), sgn(.O))
}
