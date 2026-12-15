package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	printf("%s %s %lld %lld\n", os_name, arch_name, tagged_value(), ignored_absent)
}
