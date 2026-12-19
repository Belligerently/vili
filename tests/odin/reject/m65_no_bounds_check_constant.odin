// expect-error: syntax
// M6.5: `#no_bounds_check` on a constant declaration (upstream's own message).
package main

main :: proc() {
	#no_bounds_check K :: 3
	_ = K
}
