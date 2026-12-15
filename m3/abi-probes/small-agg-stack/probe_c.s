	.build_version macos, 27, 2	sdk_version 27, 2
	.section	__TEXT,__text,regular,pure_instructions
	.globl	_call_c                         ; -- Begin function call_c
	.p2align	2
_call_c:                                ; @call_c
	.cfi_startproc
; %bb.0:
	sub	sp, sp, #48
	stp	x29, x30, [sp, #32]             ; 16-byte Folded Spill
	add	x29, sp, #32
	.cfi_def_cfa w29, 16
	.cfi_offset w30, -8
	.cfi_offset w29, -16
	mov	w8, #11                         ; =0xb
	movk	w8, #12, lsl #16
	str	x8, [sp, #24]
	mov	w8, #10                         ; =0xa
	mov	w9, #9                          ; =0x9
	strb	w8, [sp, #16]
	str	x9, [sp, #8]
	mov	w8, #8                          ; =0x8
	strb	w8, [sp]
	mov	x0, #0                          ; =0x0
	mov	w1, #1                          ; =0x1
	mov	w2, #2                          ; =0x2
	mov	w3, #3                          ; =0x3
	mov	w4, #4                          ; =0x4
	mov	w5, #5                          ; =0x5
	mov	w6, #6                          ; =0x6
	mov	w7, #7                          ; =0x7
	bl	_take
	ldp	x29, x30, [sp, #32]             ; 16-byte Folded Reload
	add	sp, sp, #48
	ret
	.cfi_endproc
                                        ; -- End function
.subsections_via_symbols
