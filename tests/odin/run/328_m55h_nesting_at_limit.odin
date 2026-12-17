// M5.5 hardening (R-73): code exactly at the nesting limit is accepted, as by the official
// compiler: a 96-term chain, 95 parentheses and 47 nested ifs.
package main

foreign import libc "system:System"
foreign libc { puts :: proc "c" (s: cstring) -> i32 --- }

main :: proc() {
	a := 1
	x := a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a
	y := (((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((a)))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))
	if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { if a > 0 { a += 1 } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } }
	if x == 96 && y == 1 && a == 2 {
		puts("nesting ok")
	}
}
