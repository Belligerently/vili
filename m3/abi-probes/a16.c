#include <stdint.h>
typedef struct __attribute__((aligned(16))) { int64_t a, b; } A16;
extern void f1(int32_t p, A16 x);
extern void f2(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, int64_t g, A16 x);
extern void f3(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, int64_t g, int64_t h, int32_t p, A16 x);
extern void f4(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, int64_t g, int64_t h, int32_t p, __int128 x);
extern void f5(int32_t p, __int128 x);
void g(void) { A16 v = {1, 2}; f1(7, v); f2(1,2,3,4,5,6,7, v); f3(1,2,3,4,5,6,7,8,9, v); f4(1,2,3,4,5,6,7,8,9,(__int128)11); f5(3, (__int128)12); }
