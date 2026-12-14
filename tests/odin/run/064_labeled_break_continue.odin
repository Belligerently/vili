// Tests labeled break/continue across nested for loops (C-style, range, infinite) and break out of switch inside loops.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	outer: for i := 0; i < 5; i += 1 {
		for j := 0; j < 5; j += 1 {
			if j > i { continue outer }
			if i == 4 { break outer }
			printf("(%lld,%lld)", i, j)
		}
	}
	printf("\n")

	found_i, found_j := -1, -1
	search: for i in 1..<20 {
		for j in 1..<20 {
			if i * j == 91 {
				found_i, found_j = i, j
				break search
			}
		}
	}
	printf("found %lld*%lld=91\n", found_i, found_j)

	// three levels
	count := 0
	a: for x in 0..<4 {
		b: for y in 0..<4 {
			for z in 0..<4 {
				if z == 2 { continue b }
				if y == 3 { continue a }
				if x == 3 { break a }
				count += 1
			}
		}
	}
	printf("count=%lld\n", count)

	// label on infinite loop
	n := 0
	loop: for {
		for {
			n += 1
			if n % 7 == 0 { continue loop }
			if n > 30 { break loop }
		}
	}
	printf("n=%lld\n", n)

	// break inside switch only exits the switch; labeled break exits the loop
	k := 0
	lp: for i := 0; i < 10; i += 1 {
		switch i {
		case 2:
			break
		case 5:
			break lp
		case:
			k += i
		}
		k += 100
	}
	printf("k=%lld\n", k)

	// unlabeled break/continue affect innermost loop only
	total := 0
	for i in 0..<4 {
		for j in 0..<4 {
			if j == 2 { break }
			total += 10 * i + j
		}
		if i == 1 { continue }
		total += 1000
	}
	printf("total=%lld\n", total)
}
