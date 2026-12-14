# VM value representation

`src/vm/value/value.rs` defines `Value` as two 64-bit words with C-compatible layout. The tag identifies the type. The payload holds an integer, a boolean, a float bit pattern, a date in milliseconds, a callable index or a heap pointer. `tag.rs` defines the current numeric tags. `nan_boxing.rs` contains float packing and NaN normalization.

A heap value refers to an `Arc`-owned object. Copying a `Value` copies its two words. An independent owner must retain the reference and release it when done. `ref_count.rs` dispatches retention and release by tag. Function values hold indices and have no heap ownership.

Strings hold bytes. Operations that need text decode those bytes at the appropriate boundary. SQL values, JSON values and bytecode values are converted at their respective runtime boundaries. See [heap objects](vm_objects.md) and [native calls](../runtime/runtime_core.md).
