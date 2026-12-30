Use this to add, change, rename or move (`*** Move to`) and delete (`*** Delete File`) text files instead of commands like Remove-Item, del, rm or mv. All or nothing. Read existing files first.

*** Begin Patch
*** Update File: src/a.rs
@@ fn main() {
   let x = 1;
-  let y = 2;
+  let y = 3;
   print(x, y);
*** Update File: src/old_name.rs
*** Move to: src/new_name.rs
*** Add File: src/new.rs
+first line
+second line
*** Delete File: src/gone.rs
*** End Patch

An update has one or more pieces, in the order of the file, and each begins with `@@`. In a piece, a line that stays begins with a space, one that goes with `-`, a new one with `+`, each followed by the whole line. Give about three lines that stay above and below a change. If the same lines are in the file more than once, put a whole line from further up behind the `@@`, such as the head of the function, and if need be one more `@@` line for the next step down. `*** End of File` behind a piece says that the file ends there. New lines alone go right below the line behind `@@`, or to the end of the file without one. Give no line numbers, and name each file once.

## patch

The patch, from `*** Begin Patch` to `*** End Patch`. Its paths are relative to the workspace or absolute.
