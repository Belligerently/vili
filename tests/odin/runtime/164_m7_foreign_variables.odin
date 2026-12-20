// M7 (ols core:sys/posix 'environ'): variables in foreign blocks: read, write, address taken, '@(link_name)', and a libc pointer variable.
package main

import "core:fmt"


foreign import libc "system:System"

@(default_calling_convention="c")
foreign libc {
	optind: i32
	@(link_name="opterr") err_flag: i32
	environ: [^]cstring
}

main :: proc() {
	fmt.println(optind, err_flag)
	optind = 5
	p := &optind
	p^ += 1
	fmt.println(optind)
	n := 0
	for i := 0; environ[i] != nil; i += 1 {
		n += 1
	}
	fmt.println(n > 0)
}
