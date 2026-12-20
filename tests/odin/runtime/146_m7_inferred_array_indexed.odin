// M7 (core:log file_console_logger.odin): a '[?]T' literal with indexed elements and ranges has the highest index plus one elements.
package main

import "core:fmt"

Headers := [?]string{
	 0..<3 = "low",
	3..=4  = "mid",
	9      = "top",
}

main :: proc() {
	fmt.println(len(Headers), Headers)
	squares := [?]int{2 = 4, 0 = 0, 1 = 1}
	fmt.println(len(squares), squares)
	#assert(len(Headers) == 10)
}
