#include <stdint.h>
typedef struct { int8_t a; } S1;
typedef struct { uint8_t a; int16_t b; } S4;
extern int64_t take(int64_t a0, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5, int64_t a6, int64_t a7, int8_t p, S1 s, int8_t q, S4 t);
int64_t call_c(void) { return take(0, 1, 2, 3, 4, 5, 6, 7, 8, (S1){9}, 10, (S4){11, 12}); }
