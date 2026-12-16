package main

// M5 generated-code benchmark: core:fmt formatting into a core:strings Builder.

import "core:fmt"
import "core:strings"

N :: 60_000

main :: proc() {
	b := strings.builder_make()
	defer strings.builder_destroy(&b)
	names := [?]string{"alpha", "beta", "gamma", "delta"}
	for i in 0 ..< N {
		fmt.sbprintf(&b, "%d:%s:%x:%.3f;", i, names[i % len(names)], i * 31, f64(i) / 7)
	}
	s := strings.to_string(b)
	h: u32 = 2166136261
	for c in transmute([]u8)s { h = (h ~ u32(c)) * 16777619 }
	fmt.println(len(s), h, strings.count(s, "beta"))
}
