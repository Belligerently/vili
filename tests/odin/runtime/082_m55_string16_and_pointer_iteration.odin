package main

// M5.5: `for r in s` over `string16`, `^string` and `^string16`, forward and reverse
// (`core:strings`, `core:unicode/utf16`).
import "core:fmt"
main :: proc() {
	s := "héllo, 世界 😀!"
	p := &s
	for r, i in p { fmt.print(r, i, "") }
	fmt.println()
	#reverse for r, i in p { fmt.print(r, i, "") }
	fmt.println()
	w: string16 = "aé😀z"
	for r, i in w { fmt.print(r, i, "") }
	fmt.println()
	#reverse for r, i in w { fmt.print(r, i, "") }
	fmt.println()
	pw := &w
	n := 0
	for r in pw { n += int(r) }
	fmt.println(n)
	bad := transmute(string16)[]u16{0x61, 0xD800, 0x62, 0xDC00}
	for r, i in bad { fmt.print(r, i, "") }
	fmt.println()
}
