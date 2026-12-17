#+feature dynamic-literals
package main

// M5.5: literals of dynamic arrays and maps under `#+feature dynamic-literals` are valid Odin
// that Vili refuses explicitly (it reported a type error).
main :: proc() {
	d := [dynamic]int{1, 2}
	_ = d
}
