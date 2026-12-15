// expect-error: invalid-op
package main

@(thread_local) counter: int = 100

main :: proc() {
	counter += 1
}
