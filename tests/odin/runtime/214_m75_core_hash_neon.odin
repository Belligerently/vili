package main
import "core:fmt"
import "core:hash"
import "core:simd/arm"

main :: proc() {
	inputs := []string{"", "a", "The quick brown fox jumps over the lazy dog", "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef!"}
	for s in inputs {
		d := transmute([]u8)s
		fmt.println(len(d), hash.crc32(d), hash.crc64_xz(d), hash.adler32(d), hash.fnv64a(d), hash.murmur64a(d), hash.djb2(d))
	}
	// A long buffer reaches every SIMD path.
	big := make([]u8, 100_000)
	for i in 0..<len(big) { big[i] = u8((i * 131 + i / 7) & 0xff) }
	fmt.println(hash.crc32(big), hash.crc64_xz(big), hash.adler32(big), hash.adler32(big[3:]), hash.crc32(big[5:77777]))
	fmt.println(hash.crc32(big, 12345), hash.adler32(big[:1000], 0xdeadbeef))
	direct()
	free_all(context.temp_allocator)
	delete(big)
}

@(enable_target_feature="neon,crc,aes")
direct :: proc() {
	// The intrinsics directly.
	fmt.println(arm.__crc32b(0xffffffff, 0x61), arm.__crc32h(1, 0xbeef), arm.__crc32w(7, 0xdeadbeef), arm.__crc32d(0x12345678, 0x0123456789abcdef))
	fmt.println(arm.__crc32cb(0xffffffff, 0x61), arm.__crc32ch(1, 0xbeef), arm.__crc32cw(7, 0xdeadbeef), arm.__crc32cd(0x12345678, 0x0123456789abcdef))
	fmt.println(arm.vmull_p64(0xffffffffffffffff, 0x8000000000000001), arm.vmull_p64(0x1234_5678_9abc_def0, 0x0fed_cba9_8765_4321))
}
