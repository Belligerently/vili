package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

when ODIN_OS == .Darwin {
	X :: 1
} else when ODIN_OS == .Linux {
	X :: 2
} else {
	X :: 3
}

when ODIN_ARCH == .arm64 && !ODIN_DEBUG {
	f :: proc() -> i64 { return 7 }
} else {
	f :: proc() -> i64 { return 8 }
}

when !ODIN_NO_CRT {
	when ODIN_BUILD_MODE == .Executable {
		Y :: X * 10
	}
}

main :: proc() {
	printf("%lld %lld %lld\n", i64(X), f(), i64(Y))
	printf("%lld %lld %lld %lld %lld\n", i64(ODIN_OS), i64(ODIN_ARCH), i64(ODIN_BUILD_MODE), i64(ODIN_ENDIAN), i64(ODIN_OPTIMIZATION_MODE))
	printf("%lld %d %d %d %d %d\n", i64(ODIN_MINIMUM_OS_VERSION), ODIN_DEBUG, ODIN_NO_CRT, ODIN_TEST, ODIN_NO_RTTI, ODIN_DISABLE_ASSERT)
	printf("%d %d %d %d\n", ODIN_NO_BOUNDS_CHECK, ODIN_USE_SEPARATE_MODULES, ODIN_DEFAULT_TO_NIL_ALLOCATOR, ODIN_NO_ENTRY_POINT)
	os: cstring = ODIN_OS_STRING
	arch: cstring = ODIN_ARCH_STRING
	end: cstring = ODIN_ENDIAN_STRING
	vendor: cstring = ODIN_VENDOR
	printf("%s %s %s %s\n", os, arch, end, vendor)
}
