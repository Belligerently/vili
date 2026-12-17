// expect-error: syntax
// M5.5: a line of a multi-line string indented less than its closing delimiter.
package main

X :: """
  a
 b
  """

main :: proc() {}
