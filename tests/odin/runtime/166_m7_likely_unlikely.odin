// M7 (ols core:encoding/base64): intrinsics.likely and unlikely give their boolean (constant when it is), for distinct booleans too; no branch hint is emitted.
package main

import "core:fmt"
import "base:intrinsics"

B :: distinct bool

main :: proc() {
	x := 3
	if intrinsics.unlikely(x > 5) { fmt.println("big") } else { fmt.println("small") }
	if intrinsics.likely(x == 3) { fmt.println("three") }
	C :: intrinsics.likely(true)
	b: B = true
	fmt.println(C, intrinsics.unlikely(b), intrinsics.expect(x, 3))
}
