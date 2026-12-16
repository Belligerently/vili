// expect-error: arg-count
// M5: at most two identifiers in a for-in loop (upstream check_range_stmt), also for maps.
package main

main :: proc() {
	m: map[int]int
	for k, &v, extra in m {
		_, _, _ = k, v, extra
	}
}
