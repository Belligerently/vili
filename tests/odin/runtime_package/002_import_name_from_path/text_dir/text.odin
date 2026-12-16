package some_other_name

import "core:strings"

COUNT :: 3

shout :: proc(s: string) -> string {
	return strings.to_upper(s, context.temp_allocator)
}
