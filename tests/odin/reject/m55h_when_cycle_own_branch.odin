// expect-error: invalid-op
// M5.5 hardening (R-73): taking both branches is consistent, but each branch is needed to
// decide its own condition, so the 'when's cannot be decided.
package main
when Y == 1 { X :: 1 }
when X == 1 { Y :: 1 }
main :: proc() {}
