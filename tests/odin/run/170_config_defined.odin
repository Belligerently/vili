package main

foreign import libc "system:System"

foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

// `#config` without `-define` takes its default; `#defined` tests whether a name is declared
// (in scope, at that point of checking) and is a constant boolean usable in `when`.

LEVEL :: #config(VILI_TEST_LEVEL, 3)
NAME_LEN :: len(#config(VILI_TEST_NAME, "default"))
FLAG :: #config(VILI_TEST_FLAG, false)

helper :: proc() -> int {return 7}

main :: proc() {
	printf("level %d name %d flag %d\n", i32(LEVEL), i32(NAME_LEN), i32(FLAG))
	when #defined(helper) {
		printf("helper %d\n", i32(helper()))
	}
	when #defined(not_declared_anywhere) {
		printf("unexpected\n")
	} else {
		printf("not declared\n")
	}
	when #defined(printf) && !#defined(LEVEL_X) {
		printf("both\n")
	}
	printf("line %d\n", i32(#line))
	when LEVEL > 2 && !FLAG {
		printf("level branch\n")
	}
}
