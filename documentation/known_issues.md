# Known issues

## Map key types in key-value loops

In `for key, value in map`, the type checker incorrectly assigns `s` to the
key variable for every map key type. Assigning a key from `map:i<->s` to an
`i` variable can therefore fail with S103. At runtime the key retains its
declared type; an integer key reports `"int"` and keeps its integer value.
