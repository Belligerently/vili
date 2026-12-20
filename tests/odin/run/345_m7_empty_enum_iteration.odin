// M7 (maintainability review): iterating over an enum type with no fields runs the body
// zero times; it was an internal error when the loop variable was named.
package main

foreign import libc "system:System"
foreign libc {
	putchar :: proc "c" (c: i32) -> i32 ---
}

Empty :: enum {}
One :: enum { A }

main :: proc() {
	n := 0
	for e, i in Empty {
		_ = e
		n += i + 1
	}
	for e in One {
		n += int(e) + 10
	}
	putchar(i32(48 + n))
	putchar(10)
}
