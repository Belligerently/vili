// M7.5: the ARMv8 cryptographic extension intrinsics of core:simd/arm (SHA-1, SHA-256,
// SHA-512, AES), which Vili expands into scalar code from the Arm pseudocode while the
// official compiler emits the instructions: every intrinsic on pseudo-random inputs, then
// core:crypto's hashes and AES, which take their hardware paths on this machine.
package main

import "core:fmt"
import "core:simd/arm"
import "core:crypto/legacy/sha1"
import "core:crypto/sha2"
import "core:crypto/aes"
import "core:encoding/hex"

state: u64 = 0x9E3779B97F4A7C15

next :: proc "contextless" () -> u64 {
	state ~= state << 13
	state ~= state >> 7
	state ~= state << 17
	return state
}

v32 :: proc "contextless" () -> arm.uint32x4_t {
	a, b := next(), next()
	return {u32(a), u32(a >> 32), u32(b), u32(b >> 32)}
}

v64 :: proc "contextless" () -> arm.uint64x2_t {
	return {next(), next()}
}

v8 :: proc "contextless" () -> arm.uint8x16_t {
	return transmute(arm.uint8x16_t)v64()
}

@(enable_target_feature = "neon,sha2,sha3,aes")
direct :: proc() {
	for i in 0 ..< 6 {
		a, b, c := v32(), v32(), v32()
		e := u32(next())
		fmt.println("sha1c  ", arm.vsha1cq_u32(a, e, b))
		fmt.println("sha1p  ", arm.vsha1pq_u32(a, e, b))
		fmt.println("sha1m  ", arm.vsha1mq_u32(a, e, b))
		fmt.println("sha1h  ", arm.vsha1h_u32(e))
		fmt.println("sha1su0", arm.vsha1su0q_u32(a, b, c))
		fmt.println("sha1su1", arm.vsha1su1q_u32(a, b))
		fmt.println("s256h  ", arm.vsha256hq_u32(a, b, c))
		fmt.println("s256h2 ", arm.vsha256h2q_u32(a, b, c))
		fmt.println("s256su0", arm.vsha256su0q_u32(a, b))
		fmt.println("s256su1", arm.vsha256su1q_u32(a, b, c))
		p, q, r := v64(), v64(), v64()
		fmt.println("s512h  ", arm.vsha512hq_u64(p, q, r))
		fmt.println("s512h2 ", arm.vsha512h2q_u64(p, q, r))
		fmt.println("s512su0", arm.vsha512su0q_u64(p, q))
		fmt.println("s512su1", arm.vsha512su1q_u64(p, q, r))
		x, k := v8(), v8()
		fmt.println("aese   ", arm.vaeseq_u8(x, k))
		fmt.println("aesd   ", arm.vaesdq_u8(x, k))
		fmt.println("aesmc  ", arm.vaesmcq_u8(x))
		fmt.println("aesimc ", arm.vaesimcq_u8(x))
		_ = i
	}
}

main :: proc() {
	direct()

	msg := "The quick brown fox jumps over the lazy dog"
	long := make([]byte, 100_003)
	defer delete(long)
	for i in 0 ..< len(long) {
		long[i] = byte(next())
	}
	{
		ctx: sha1.Context
		d: [sha1.DIGEST_SIZE]byte
		sha1.init(&ctx); sha1.update(&ctx, transmute([]byte)msg); sha1.final(&ctx, d[:])
		fmt.println("sha1  ", string(hex.encode(d[:], context.temp_allocator)))
		sha1.init(&ctx); sha1.update(&ctx, long); sha1.final(&ctx, d[:])
		fmt.println("sha1 L", string(hex.encode(d[:], context.temp_allocator)))
	}
	{
		ctx: sha2.Context_256
		d: [sha2.DIGEST_SIZE_256]byte
		sha2.init_256(&ctx); sha2.update(&ctx, transmute([]byte)msg); sha2.final(&ctx, d[:])
		fmt.println("sha256  ", string(hex.encode(d[:], context.temp_allocator)))
		sha2.init_256(&ctx); sha2.update(&ctx, long); sha2.final(&ctx, d[:])
		fmt.println("sha256 L", string(hex.encode(d[:], context.temp_allocator)))
	}
	{
		ctx: sha2.Context_512
		d: [sha2.DIGEST_SIZE_512]byte
		sha2.init_512(&ctx); sha2.update(&ctx, transmute([]byte)msg); sha2.final(&ctx, d[:])
		fmt.println("sha512  ", string(hex.encode(d[:], context.temp_allocator)))
		sha2.init_512(&ctx); sha2.update(&ctx, long); sha2.final(&ctx, d[:])
		fmt.println("sha512 L", string(hex.encode(d[:], context.temp_allocator)))
	}
	{
		// FIPS-197 appendix C.1 (AES-128) and C.3 (AES-256).
		key128, _ := hex.decode(transmute([]byte)string("000102030405060708090a0b0c0d0e0f"), context.temp_allocator)
		key256, _ := hex.decode(transmute([]byte)string("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"), context.temp_allocator)
		plain, _ := hex.decode(transmute([]byte)string("00112233445566778899aabbccddeeff"), context.temp_allocator)
		for key in ([][]byte{key128, key256}) {
			ctx: aes.Context_ECB
			aes.init_ecb(&ctx, key)
			ct, back: [16]byte
			aes.encrypt_ecb(&ctx, ct[:], plain)
			aes.decrypt_ecb(&ctx, back[:], ct[:])
			fmt.println("aes", len(key) * 8, string(hex.encode(ct[:], context.temp_allocator)), string(hex.encode(back[:], context.temp_allocator)))
		}
	}
}
