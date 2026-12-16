# Known issues

## Map key types in key-value loops

In `for key, value in map`, the type checker incorrectly assigns `s` to the
key variable for every map key type. Assigning a key from `map:i<->s` to an
`i` variable can therefore fail with S103. At runtime the key retains its
declared type; an integer key reports `"int"` and keeps its integer value.

## Docker deployment command

The current executable treats `deploy` as a source filename instead of
dispatching `xcx deploy docker` to the deployment module. As a result,
`xcx deploy docker --help` fails to read a file named `deploy` and exits 1.
The deployment module exists, but its command-line entry is not connected.
