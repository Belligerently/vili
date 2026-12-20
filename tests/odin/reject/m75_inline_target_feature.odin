// expect-error: invalid-op
// M7.5: a '#force_inline' procedure that enables target features (core:simd/arm's
// '__crc32b' enables "crc") is inlined into its caller, which must enable them too
// (upstream check_call_expr).
package main

import "core:fmt"
import "core:simd/arm"

main :: proc() {
	fmt.println(arm.__crc32b(0xffffffff, 0x61))
}
