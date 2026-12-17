package main

// M5.5: compound literals whose type is parenthesized, `&([dynamic]T){}` (upstream
// `is_literal_type` unparenthesizes; `core:encoding/csv`).
import "core:fmt"
P :: struct { x, y: int }
main :: proc() {
	dst: ^[dynamic]string
	if dst == nil { dst = &([dynamic]string){} }
	append(dst, "a")
	p := (P){1, 2}
	q := ([2]int){3, 4}
	fmt.println(dst^, p, q)
}
