package main

// M5.5: `k in p` and `k not_in p` with `p: ^map[K]V` (`core:text/i18n`).
import "core:fmt"
main :: proc() {
	m: map[string]int
	m["a"] = 1
	p := &m
	fmt.println("a" in p, "b" in p, "b" not_in p)
	delete(m)
}
