// expect-error: syntax
// M5.5: the closing delimiter of a multi-line string must be on its own line.
package main

X :: """
  a
    b
 x """

main :: proc() {}
