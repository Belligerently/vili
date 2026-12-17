// M5.5: lists of constant declarations, package-level and local (`MAC_EID_ROMAN, MAC_EID_ARABIC ::
// 0, 4` in vendor:stb/truetype, `_, _, _ :: intrinsics, strconv, math` in core:math/fixed).
package main

import "core:fmt"
import "core:strconv"
import "base:intrinsics"

_, _ :: intrinsics, strconv

MAC_EID_ROMAN,    MAC_EID_ARABIC :: 0, 4
MAC_EID_JAPANESE, MAC_EID_HEBREW :: 1, 5
A, B : u8 : 7, 250
S, F :: "str", 2.5

main :: proc() {
	X, Y : i16 : -3, 4
	fmt.println(X, Y, type_of(X) == i16)
	fmt.println(MAC_EID_ROMAN, MAC_EID_ARABIC, MAC_EID_JAPANESE, MAC_EID_HEBREW)
	fmt.println(A, B, type_of(B) == u8, S, F)
}
