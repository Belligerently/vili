// Tests fallthrough in switch cases: chains of fallthrough, fallthrough into default, interaction with break.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

chain :: proc(n: i32) {
	printf("chain(%d):", n)
	switch n {
	case 0:
		printf(" zero")
		fallthrough
	case 1:
		printf(" one")
		fallthrough
	case 2:
		printf(" two")
	case 3:
		printf(" three")
		fallthrough
	case:
		printf(" default")
	}
	printf("\n")
}

days_after :: proc(month: i32) -> i32 {
	// sum of days in months from `month` through 4 (non-leap)
	total: i32 = 0
	switch month {
	case 1:
		total += 31
		fallthrough
	case 2:
		total += 28
		fallthrough
	case 3:
		total += 31
		fallthrough
	case 4:
		total += 30
	}
	return total
}

main :: proc() {
	for n: i32 = 0; n <= 5; n += 1 {
		chain(n)
	}
	for m: i32 = 0; m <= 5; m += 1 {
		printf("days_after(%d)=%d\n", m, days_after(m))
	}
	// fallthrough with tagless switch skips the next condition
	x := 5
	switch {
	case x > 3:
		printf("gt3 ")
		fallthrough
	case x > 100:
		printf("gt100(fell) ")
	case x > 1:
		printf("gt1 ")
	}
	printf("\n")
	// fallthrough into a range case
	v: u8 = 3
	switch v {
	case 3:
		printf("three ")
		fallthrough
	case 10..<20:
		printf("teen ")
	case:
		printf("none ")
	}
	printf("\n")
	// fallthrough inside a loop with break after
	acc := 0
	for i in 0..<4 {
		switch i {
		case 0, 1:
			acc += 1
			fallthrough
		case 2:
			acc += 10
			if i == 1 { break }
			acc += 100
		case:
			acc += 1000
		}
	}
	printf("acc=%lld\n", acc)
}
