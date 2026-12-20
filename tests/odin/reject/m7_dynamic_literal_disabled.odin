// expect-error: invalid-op
// M7: without '#+feature dynamic-literals' (or -dynamic-literals), a non-empty dynamic array or map literal is rejected at the literal (upstream check_for_dynamic_literals).
package main

main :: proc() {
	empty := [dynamic]int{}
	_ = empty
	m := map[string]int{"a" = 1}
	_ = m
}
