package main

import "core:fmt"
import "core:unicode"
import "core:unicode/utf8"
import "core:strings"

main :: proc() {
	s := "héllo, 世界! ½"
	fmt.println(len(s), utf8.rune_count_in_string(s))
	for r, i in s {
		fmt.printf("%d:%c(%d) ", i, r, utf8.rune_size(r))
	}
	fmt.println()
	upper := strings.to_upper(s)
	fmt.println(upper)
	fmt.println(unicode.is_letter('é'), unicode.is_digit('٣'), unicode.is_space(' '), unicode.is_upper('Ä'))
	buf, n := utf8.encode_rune('€')
	fmt.println(buf[:n], n)
	r, size := utf8.decode_rune_in_string("€uro")
	fmt.println(r, size)
	bad := []u8{0xff, 0xfe}
	fmt.println(utf8.valid_string("ok"), utf8.valid_string(string(bad)))
	rev := strings.reverse(s)
	fmt.println(rev)
	runes := utf8.string_to_runes(s)
	defer delete(runes)
	fmt.println(len(runes), runes[1])
}
