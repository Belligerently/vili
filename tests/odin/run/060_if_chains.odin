// Tests if / else if / else chains, init statements, nested ifs, and shadowing in init statements.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

classify :: proc(x: i32) -> i32 {
	if x < -100 {
		return -2
	} else if x < 0 {
		return -1
	} else if x == 0 {
		return 0
	} else if x <= 100 {
		return 1
	} else {
		return 2
	}
}

square :: proc(x: i32) -> i32 { return x * x }

grade :: proc(score: i32) -> rune {
	if score >= 90 { return 'A' }
	if score >= 80 { return 'B' }
	if score >= 70 { return 'C' }
	return 'F'
}

main :: proc() {
	for v: i32 = -200; v <= 200; v += 50 {
		printf("classify(%d)=%d\n", v, classify(v))
	}
	for i: i32 = -3; i <= 3; i += 1 {
		if s := square(i); s > 4 {
			printf("%d: big %d\n", i, s)
		} else if s == 0 {
			printf("%d: zero\n", i)
		} else {
			printf("%d: small %d\n", i, s)
		}
	}
	x: i32 = 5
	if x := x * 10; x > 20 {
		printf("inner x=%d\n", x)
	}
	printf("outer x=%d\n", x)
	if y := x + 1; y > 100 {
		printf("no\n")
	} else if z := y * 2; z == 12 {
		printf("y=%d z=%d\n", y, z)
	}
	printf("grades: %c %c %c %c\n", grade(95), grade(85), grade(72), grade(10))
	// nested ifs with bool logic
	for a := 0; a < 2; a += 1 {
		for b := 0; b < 2; b += 1 {
			if a == 1 {
				if b == 1 { printf("11 ") } else { printf("10 ") }
			} else {
				if b == 1 { printf("01 ") } else { printf("00 ") }
			}
		}
	}
	printf("\n")
	// empty branches
	if x > 0 {
	} else {
		printf("unreachable\n")
	}
	if !(x > 0) {
	} else if x == 5 {
		printf("five\n")
	}
}
