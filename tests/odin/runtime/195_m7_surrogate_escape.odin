// M7 (R-78): a surrogate code point in a \u escape is accepted and becomes U+FFFD, in rune and
// string literals, as upstream.
package main

import "core:fmt"

main :: proc() {
	r := '\uD800'
	s := "a\uD800b\U0010FFFF"
	fmt.println(i32(r), transmute([]u8)s, len(s))
}
