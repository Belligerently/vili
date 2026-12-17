// expect-unsupported
// M5.5 (audit A-13): repeated squaring of a constant grows without bound (upstream needs
// gigabytes and seconds per level); Vili refuses integer constants wider than 65,536 bits.
package main
X :: (1 << 1000) * (1 << 1000) * (1 << 1000)
Y :: X * X * X * X
Z :: Y * Y * Y * Y
W :: Z * Z * Z * Z
main :: proc() {}
