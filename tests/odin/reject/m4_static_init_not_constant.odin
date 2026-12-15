// expect-error: invalid-op
package main

table := [3]int{7, 8, 9}

main :: proc() {
	@(static) p: ^int = &table[1]
	p^ += 1
}
