#include <stdint.h>
#include <stdio.h>

typedef struct { int8_t a; } S1;
typedef struct { uint8_t a; int16_t b; } S4;

void take(int64_t a0, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5, int64_t a6, int64_t a7,
          int8_t p, S1 s, int8_t q, S4 t) {
	printf("p=%d s.a=%d q=%d t.a=%d t.b=%d (expected p=8 s.a=9 q=10 t.a=11 t.b=12)\n", p, s.a, q, t.a, t.b);
}
