# Math library

mathlib is implemented in XCX and is bundled with the distribution. A
project-local copy can be installed with PAX:

```sh
xcx pax add mathlib@5.0.0
```

```xcx
include "math.xcx" as math;

f: root = math.sqrt_f(144.0);
f: distance = math.hypot(3.0, 4.0);
f: wave = math.sin_f(math.PI / 4.0);
i: choices = math.combinations(10, 3);
```

Keep the complete library directory when vendoring it. Relative includes
inside the library must remain available. The [mathlib reference](../../lib/mathlib/README.md)
lists all constants and functions.

## Numerical values

Float results are binary64 approximations. `PI`, `TAU`, `E` and the other
mathematical constants use binary64 precision. `INF` is positive infinity;
`INT_MIN` and `INT_MAX` are the signed 64-bit bounds. `EPSILON` is the
library comparison tolerance 0.000000001.

| Functions | Accepted values and behavior |
| --- | --- |
| `sqrt_f` | Nonnegative values, including positive infinity; preserves zero's sign; rejects NaN |
| `cbrt_f` | Both signs, including infinities; preserves zero's sign; rejects NaN |
| `nroot_f` | Finite input and a nonzero signed degree; negative input requires an odd degree; zero with a negative degree raises an error |
| `pow_f` | Signed 64-bit exponent; zero with a negative exponent raises an error; floating overflow and underflow follow binary64 arithmetic |
| `hypot`, `hypot3`, `dist2d`, `dist3d` | Scale intermediate calculations for very large and very small arguments |
| `sin_f`, `cos_f` | Finite arguments, including large magnitudes; nonfinite arguments raise an error |
| `tan_f` | Raises an error when the computed cosine has magnitude below `EPSILON` |
| `asin_f`, `acos_f` | Inputs in [-1, 1], including both endpoints |
| `ln_f`, `log2_f`, `log10_f` | Positive finite inputs |
| `log_base` | Positive finite input and positive finite base other than 1 |
| `exp_f` | Finite inputs; reports overflow and returns zero on underflow |
| `sinh_f`, `cosh_f` | Finite inputs; report an unrepresentable result |
| `tanh_f` | Finite inputs and infinities; rejects NaN |

Domain and checked overflow failures raise `halt.error`. Use a fiber's
`on halt.error` arm when recovery is required; ordinary function calls
do not implicitly recover.

## Integer calculations

`combinations` returns exact signed 64-bit results and reports overflow.
Invalid selections return zero. `catalan` returns exact results for indices
0 through 35 and reports negative arguments or overflow.

`abs_i`, `gcd` and `reverse_int` raise an error when their mathematical
result cannot fit in `i`. The digit helpers support `INT_MIN`, including
its 19-digit magnitude.

`popcount` counts set bits in the absolute magnitude. It does not count
the two's complement representation of a negative number and excludes
`INT_MIN`, whose positive magnitude does not fit in `i`.

Other integer helpers retain native signed 64-bit arithmetic. Their
intermediate calculations and results must fit: factorials fit through
20 and Fibonacci numbers through 92. They do not provide arbitrary
precision or universal overflow detection. Float-to-integer helpers
require a finite, representable integer result.

## Statistics and conversions

`weighted_mean` accepts finite values and weights with a nonzero weight
sum. `correlation` requires equally sized, nonconstant finite arrays with
at least two elements. `median` sorts its input array in place because
arrays have reference semantics. `remap` requires distinct source endpoints.

Length and mass conversions use international definitions. Gallon and
fluid-ounce conversions use US liquid units. Data-size conversions use
factors of 1024.
