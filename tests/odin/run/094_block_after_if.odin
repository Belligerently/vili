// Regression (found by `difftest gen`, M2): a block statement on the line after an `if` body.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	x := 1
	for i in 0..<3 {
		if i == 1 { continue }
		{
			y := x + i
			printf("%lld\n", y)
		}
	}
	if x > 0 { x += 1 }
	{
		x *= 10
	}
	if x > 100 {
		x = 0
	}
	else {
		x += 5
	}
	printf("%lld\n", x)
}
