package main

import "core:fmt"
import "core:slice"

main :: proc() {
	xs: [dynamic]int
	defer delete(xs)
	for i in 0..<20 {
		append(&xs, (i * 37) % 23)
	}
	fmt.println(xs[:], len(xs), cap(xs) >= 20)
	slice.sort(xs[:])
	fmt.println(xs[:])
	ordered_remove(&xs, 0)
	unordered_remove(&xs, 0)
	pop(&xs)
	inject_at(&xs, 1, 100)
	fmt.println(xs[:5], len(xs))

	m := make(map[string]int)
	defer delete(m)
	words := []string{"apple", "pear", "apple", "fig", "pear", "apple"}
	for w in words {
		m[w] += 1
	}
	keys, _ := slice.map_keys(m)
	defer delete(keys)
	slice.sort(keys)
	for k in keys {
		fmt.printf("%s=%d ", k, m[k])
	}
	fmt.println(len(m))
	delete_key(&m, "fig")
	_, ok := m["fig"]
	fmt.println(ok, "apple" in m)

	ids := make(map[int]string)
	defer delete(ids)
	ids[1] = "one"
	ids[2] = "two"
	fmt.println(ids[2], len(ids))
	fmt.println(slice.contains(xs[:], 100), slice.linear_search(xs[:], 100))
}
