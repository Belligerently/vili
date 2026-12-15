// expect-error: invalid-op
package main

seven :: proc() -> int { return 7 }

main :: proc() {
	@(thread_local) f: proc() -> int = seven
	_ = f()
}
