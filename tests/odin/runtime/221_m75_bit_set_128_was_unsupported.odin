// A bit_set wider than 64 bits (M3B: refused as unsupported, in tests/odin/unsupported as
// 018_bit_set_128; M7.5: operations lowered in memory, so it moved here and prints).
package main

import "core:fmt"

B :: bit_set[0..<100]

main :: proc() {
	b: B
	b |= {70}
	n := 99
	b += {n, 3}
	fmt.println(b, card(b), 70 in b, 71 in b, b > {70}, ~b == B{} ~ ~b)
}
