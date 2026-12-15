// expect-error: invalid-op
package main

main :: proc() {
	@(static, thread_local) x: int
	x += 1
}
