// M7.5 final audit: `x in s` reads the stored bit at index `x - lower` (computed in the
// set's backing integer type), as upstream's lb_build_binary_in, also when `x` is outside
// the set's declared range; a set holds such bits only through transmute. Vili masked to
// the declared range and answered false.
package main

import "core:fmt"

B :: bit_set[0..<200; [4]u64]
N :: bit_set[0..<10; u16]
S :: bit_set[3..<9; u8]
L :: bit_set[0..<40; u64]

main :: proc() {
	z := transmute(B)[4]u64{0, 0, 0, ~u64(0)}
	i := 255
	fmt.println(255 in z, i in z, 199 in z, 210 in z, 0 in z, 192 in z, 191 in z)
	n := transmute(N)u16(0xffff)
	ks := [?]int{-1, 0, 9, 10, 12, 15, 16, 17, 65535, 65536 + 3}
	for k in ks {
		fmt.print(k in n, "")
	}
	fmt.println()
	s := transmute(S)u8(0b1000_0101)
	for k in -2 ..= 12 {
		fmt.print(k in s, "")
	}
	fmt.println()
	l := transmute(L)(u64(1) << 63 | 1 << 41 | 1)
	for k in ([?]int{0, 41, 63, 64, -1}) {
		fmt.print(k in l, k not_in l, "")
	}
	fmt.println()
	n2: N = {1, 9}
	fmt.println(1 in n2, 9 in n2, 2 in n2, card(n2))
}
