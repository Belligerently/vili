// expect-error: syntax
// M5.5 hardening (R-73): each switch adds three levels (the statement, its clause list and
// the clause), so 32 nested switches exceed the limit of 100.
package main
main :: proc() {
	a := 1
	switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: switch a { case 1: a = 2 } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } }
}
