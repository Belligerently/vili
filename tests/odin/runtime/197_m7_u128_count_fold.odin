// M7 (maintainability review MR-29): the constant fold of count_ones/count_trailing_zeros truncated
// u128 constants above max(i128) to 0 (printed "0 128"; official "3 127").
package main

import "core:fmt"
import "base:intrinsics"

C :: u128(1) << 127 | 5
N :: intrinsics.count_ones(C)
T :: intrinsics.count_trailing_zeros(u128(1) << 127)

main :: proc() {
	fmt.println(N, T)
}
