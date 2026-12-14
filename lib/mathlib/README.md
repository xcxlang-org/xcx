# mathlib

Standard math library for [XCX](https://xcxlang.com). Provides constants, arithmetic, trigonometry, statistics, geometry, combinatorics, unit conversion, and bit operations — all implemented in pure XCX with no external dependencies.

## Installation

Install the package from your project's root directory:

```sh
xcx pax add mathlib@5.0.0
```

PAX declares the dependency in `project.toml`, installs the files in
`lib/mathlib/`, and records the resolved release in `pax.lock`.
Commit the manifest and lockfile with your project. Run `xcx pax install`
to restore the locked dependencies on another machine.

mathlib also ships bundled with the XCX distribution. When your project
has no local copy, the compiler resolves the include against the
installation's `lib/` directory automatically.

## Usage

```xcx
include "math.xcx" as math;

f: area = math.circle_area(5.0);
f: root = math.sqrt_f(144.0);
f: angle = math.sin_f(math.PI / 4.0);
```

## Numerical behavior

Floating-point results are binary64 approximations. `ln_f` requires a
positive finite argument. `exp_f` rejects non-finite arguments and
overflow, and returns zero when the result underflows. `asin_f` and
`acos_f` accept both endpoints of [-1, 1].

`nroot_f` accepts signed nonzero degrees; a negative argument requires an
odd degree. Zero has a zero root for positive degrees, while a negative
degree at zero raises `halt.error`.

`combinations` returns an exact signed 64-bit integer when representable
and raises `halt.error` on overflow. Invalid selections still return zero.
Catch domain and overflow failures with `on halt.error`.

`sqrt_f` accepts nonnegative values, including positive infinity. `cbrt_f`
accepts either sign and preserves signed zero and infinity. Both reject
NaN. `hypot`, `hypot3`, and the distance helpers scale their arguments to
avoid squaring a large value or losing a tiny value before taking a root.

`sin_f` and `cos_f` accept every finite binary64 argument. `tan_f` raises
`halt.error` when the computed cosine has magnitude below `EPSILON`.
`sinh_f` and `cosh_f` require finite inputs and report result overflow;
`tanh_f` also accepts infinities, returning -1 or 1. NaN is rejected.

`pow_f` accepts the full signed 64-bit exponent range. A negative exponent
at zero raises `halt.error`; floating overflow and underflow produce
infinity and zero according to binary64 arithmetic.

`weighted_mean` accepts finite values and weights with a nonzero weight
sum. `correlation` requires equal-length, nonconstant finite arrays with
at least two elements. `remap` requires distinct source endpoints.
`median` sorts its input array in place.

`catalan` returns exact results for 0 through 35 and reports negative
arguments or overflow. `abs_i`, `gcd`, and `reverse_int` raise `halt.error`
when their mathematical result cannot fit in a signed 64-bit integer.
Digit helpers accept the minimum signed integer as well as other inputs.
`popcount` counts bits of the absolute magnitude, rather than a two's
complement representation; its input must not be `INT_MIN`.

The remaining integer helpers use native signed 64-bit arithmetic. Keep
their results and intermediate calculations representable: factorials fit
through 20 and Fibonacci numbers through 92. These helpers do not provide
arbitrary precision or universal overflow detection. Float-to-integer
helpers likewise require a finite, representable integer result.

`INF` is positive infinity. `INT_MIN` and `INT_MAX` are the signed 64-bit
bounds; `EPSILON` remains the library's comparison tolerance of 0.000000001.
Unit conversions use international feet, inches, miles, avoirdupois pounds
and ounces, and US liquid gallons and fluid ounces. Data-size conversions
use factors of 1024.

## Tests

From the source repository root, run these with XCX 5.0a:

```sh
xcx tests/api_contract.xcx
xcx tests/boundary_contract.xcx
```

The first program checks every public function and constant. The second
checks numerical boundaries and scaling behavior. Both fail with a
nonzero exit code if any assertion fails. Preserve the complete `src/`
directory when vendoring the library so its relative includes remain valid.

## Contents

| Module | Functions |
|---|---|
| Constants | `PI`, `E`, `TAU`, `PHI`, `SQRT2`, `SQRT3`, `LN2`, `LN10`, `LOG2E`, `INF`, `EPSILON`, `INT_MAX`, `INT_MIN` |
| Integer math | `abs_i`, `min_i`, `max_i`, `clamp_i`, `sign_i`, `wrap_i`, `same_sign` |
| Float math | `abs_f`, `min_f`, `max_f`, `clamp_f`, `sign_f`, `floor_f`, `ceil_f`, `round_f`, `round_to`, `frac`, `lerp`, `lerp_clamped`, `smoothstep`, `remap`, `nearly_equal` |
| Powers & roots | `pow_i`, `pow_f`, `sqrt_f`, `cbrt_f`, `nroot_f`, `hypot`, `hypot3` |
| Logarithms & exp | `exp_f`, `ln_f`, `log2_f`, `log10_f`, `log_base` |
| Trigonometry | `sin_f`, `cos_f`, `tan_f`, `asin_f`, `acos_f`, `atan_f`, `atan2_f`, `sinh_f`, `cosh_f`, `tanh_f`, `deg_to_rad`, `rad_to_deg` |
| Number theory | `gcd`, `lcm`, `is_prime`, `next_prime`, `totient`, `factorial`, `fibonacci`, `combinations`, `permutations`, `is_even`, `is_odd`, `is_divisible`, `digits_sum`, `count_digits`, `reverse_int`, `is_palindrome_int` |
| Statistics | `sum_arr`, `sum_arr_i`, `mean`, `variance`, `variance_sample`, `std_dev`, `std_dev_sample`, `median`, `min_arr`, `max_arr`, `range_arr`, `weighted_mean`, `dot_product`, `norm_vec`, `correlation` |
| Unit conversion | length, weight, temperature, volume, speed, data |
| Geometry | `circle_area`, `circle_circumference`, `rect_area`, `rect_perimeter`, `triangle_area`, `triangle_area_heron`, `sphere_volume`, `sphere_surface`, `cylinder_volume`, `dist2d`, `dist3d` |
| Combinatorics | `derangements`, `catalan`, `surjections` |
| Bit operations | `is_pow2`, `popcount` |
