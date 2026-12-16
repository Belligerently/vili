package main

import "core:fmt"
import "core:strings"

main :: proc() {
	sb := strings.builder_make()
	defer strings.builder_destroy(&sb)
	for i in 0..<5 {
		fmt.sbprintf(&sb, "%d,", i * i)
	}
	strings.write_string(&sb, "end")
	s := strings.to_string(sb)
	fmt.println(s)
	parts := strings.split(s, ",")
	defer delete(parts)
	fmt.println(len(parts), parts[len(parts) - 1])
	joined := strings.join(parts[:3], "+")
	defer delete(joined)
	fmt.println(joined)
	fmt.println(strings.contains(s, "16"), strings.index(s, "9"), strings.has_prefix(s, "0,"), strings.count(s, ","))
	r, _ := strings.replace_all("a-b-c", "-", "::")
	fmt.println(r)
	fmt.println(strings.trim_space("  padded \t"), strings.to_lower("MiXeD"))
	f := strings.fields("  many   spaced words ")
	defer delete(f)
	fmt.println(f, len(f))
	rep := strings.repeat("ab", 3)
	defer delete(rep)
	fmt.println(rep, strings.compare("a", "b"), strings.equal_fold("Go", "GO"))
}
