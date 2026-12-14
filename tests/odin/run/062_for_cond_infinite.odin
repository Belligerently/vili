// Tests condition-only for loops and infinite for {} loops exited via break and return.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

find_first_square_over :: proc(limit: i64) -> i64 {
	n: i64 = 0
	for {
		if n * n > limit {
			return n
		}
		n += 1
	}
}

main :: proc() {
	n := 27
	steps := 0
	for n != 1 {
		if n % 2 == 0 { n /= 2 } else { n = 3 * n + 1 }
		steps += 1
	}
	printf("steps=%lld\n", steps)
	x: u32 = 1
	for x < 1000000 {
		x *= 7
	}
	printf("x=%u\n", x)
	count := 0
	for {
		count += 1
		if count == 10 { break }
	}
	printf("count=%lld\n", count)
	i := 0
	total := 0
	for {
		i += 1
		if i % 2 == 0 { continue }
		if i > 15 { break }
		total += i
	}
	printf("total=%lld\n", total)
	printf("first square over 1000=%lld, over 1e12=%lld\n", find_first_square_over(1000), find_first_square_over(1000000000000))
	// nested infinite loops with breaks
	a := 0
	for {
		b := 0
		for {
			b += 1
			if b >= a { break }
		}
		a += b
		if a > 50 { break }
	}
	printf("a=%lld\n", a)
	// condition with call and short circuit
	j := 0
	for j < 100 && j * j < 200 {
		j += 3
	}
	printf("j=%lld\n", j)
	// false condition from the start
	for false {
		printf("never\n")
	}
	done := false
	for !done {
		j -= 4
		done = j < 0
	}
	printf("j=%lld\n", j)
}
