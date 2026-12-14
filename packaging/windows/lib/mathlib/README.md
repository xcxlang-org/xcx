# mathlib

Standard math library for [XCX](https://xcxlang.com). Provides constants, arithmetic, trigonometry, statistics, geometry, combinatorics, unit conversion, and bit operations — all implemented in pure XCX with no external dependencies.

## Installation

mathlib ships bundled with the XCX distribution. When your project has no
local copy, the compiler resolves the include against the installation's
`lib/` directory automatically. To vendor a copy, place `mathlib/` inside
your project's `lib/` directory.

## Usage

```xcx
include "math.xcx" as math;

f: area = math.circle_area(5.0);
f: root = math.sqrt_f(144.0);
f: angle = math.sin_f(math.PI / 4.0);
```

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
