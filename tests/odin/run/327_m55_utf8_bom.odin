package main

// M5.5: a UTF-8 byte order mark at the start of a file is ignored, as upstream.

foreign import libc "system:System"
foreign libc { puts :: proc "c" (s: cstring) -> i32 --- }

main :: proc() { puts("bom ok") }
