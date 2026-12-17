// expect-error: invalid-op
// M5.5 hardening (R-73): a polymorphic #no_nil union declared with one variant is an
// error at its declaration, even if never instantiated (upstream tests/issues 2395).
package main
Valid :: union($T: typeid) #no_nil { T, f32 }
Invalid :: union($T: typeid) #no_nil { T }
main :: proc() { v: Valid(int); _ = v }
