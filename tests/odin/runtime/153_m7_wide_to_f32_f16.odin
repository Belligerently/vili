// M7 (core:encoding/json assign_float with T = i128): 128-bit integers convert to f32 and f16 through f64 (floattidf), rounding twice, exactly as upstream's lb_emit_conv; Vili refused this before.
package main

import "core:fmt"

conv :: proc(i: $T) {
	fmt.println(f32(i), f16(i), f64(i))
}

main :: proc() {
	big := i128(1) << 100 + 12345
	conv(big)
	conv(u128(big) * 3)
	conv(i128(-16777217))
	conv(i128(16777217))
	conv(u128(1) << 127 + 1)
	conv(i128(-1) << 126 - 3)
	conv(i128(65520))
	conv(i128(65519))
	conv(i128(-70000))
	conv(i128(0x1000001_0000000000000001))
}
