	.build_version macos, 27, 2	sdk_version 27, 2
	.section	__TEXT,__text,regular,pure_instructions
	.globl	_g                              ; -- Begin function g
	.p2align	2
_g:                                     ; @g
	.cfi_startproc
; %bb.0:
	sub	sp, sp, #80
	stp	x22, x21, [sp, #32]             ; 16-byte Folded Spill
	stp	x20, x19, [sp, #48]             ; 16-byte Folded Spill
	stp	x29, x30, [sp, #64]             ; 16-byte Folded Spill
	add	x29, sp, #64
	.cfi_def_cfa w29, 16
	.cfi_offset w30, -8
	.cfi_offset w29, -16
	.cfi_offset w19, -24
	.cfi_offset w20, -32
	.cfi_offset w21, -40
	.cfi_offset w22, -48
	mov	w19, #1                         ; =0x1
	mov	w20, #2                         ; =0x2
	mov	w0, #7                          ; =0x7
	mov	w1, #1                          ; =0x1
	mov	w2, #2                          ; =0x2
	bl	_f1
	stp	x19, x20, [sp]
	mov	w0, #1                          ; =0x1
	mov	w1, #2                          ; =0x2
	mov	w2, #3                          ; =0x3
	mov	w3, #4                          ; =0x4
	mov	w4, #5                          ; =0x5
	mov	w5, #6                          ; =0x6
	mov	w6, #7                          ; =0x7
	bl	_f2
	mov	w21, #9                         ; =0x9
	stp	x19, x20, [sp, #16]
	str	w21, [sp]
	mov	w0, #1                          ; =0x1
	mov	w1, #2                          ; =0x2
	mov	w2, #3                          ; =0x3
	mov	w3, #4                          ; =0x4
	mov	w4, #5                          ; =0x5
	mov	w5, #6                          ; =0x6
	mov	w6, #7                          ; =0x7
	mov	w7, #8                          ; =0x8
	bl	_f3
	mov	w8, #11                         ; =0xb
	stp	x8, xzr, [sp, #16]
	str	w21, [sp]
	mov	w0, #1                          ; =0x1
	mov	w1, #2                          ; =0x2
	mov	w2, #3                          ; =0x3
	mov	w3, #4                          ; =0x4
	mov	w4, #5                          ; =0x5
	mov	w5, #6                          ; =0x6
	mov	w6, #7                          ; =0x7
	mov	w7, #8                          ; =0x8
	bl	_f4
	mov	w0, #3                          ; =0x3
	mov	w1, #12                         ; =0xc
	mov	x2, #0                          ; =0x0
	ldp	x29, x30, [sp, #64]             ; 16-byte Folded Reload
	ldp	x20, x19, [sp, #48]             ; 16-byte Folded Reload
	ldp	x22, x21, [sp, #32]             ; 16-byte Folded Reload
	add	sp, sp, #80
	b	_f5
	.cfi_endproc
                                        ; -- End function
.subsections_via_symbols
