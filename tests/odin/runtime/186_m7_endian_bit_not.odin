// M7: '~' on endian-specific integers, constant and not (core:image/bng).
package main

import "core:fmt"

Raw_Flag :: u32le(0x8000_0000)
Be_Flag :: u32be(0x0000_00F0)

main :: proc() {
	n: u32le = 0x8000_1234
	m: u32be = 0x1234_56F7
	s: i16be = -300
	fmt.println(n & ~Raw_Flag, n & Raw_Flag != 0, m & ~Be_Flag, ~m, ~s, ~Raw_Flag, transmute([4]u8)(~m))
}
