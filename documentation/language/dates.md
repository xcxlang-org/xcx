# Date and Time

## Creation

Dates are created using the `date()` function or `date.now()`.

```xcx
date: d1 = date("2024-12-25");               --- YYYY-MM-DD
date: d2 = date("25/12/2024", "DD/MM/YYYY"); --- Custom format
date: now = date.now();                      --- Current system time
```

The argument may be a computed string, not only a literal:

```xcx
i: y = 2024;
date: d3 = date(y.toStr() + "-12-25");       --- built at run time
```

A string that cannot be parsed is an error: an invalid literal fails compilation
(`[S116]`), an invalid computed string raises a runtime error (`R411`).

## Properties

Date objects expose read-only integer fields:

- `.year`
- `.month` (1-12)
- `.day` (1-31)
- `.hour` (0-23)
- `.minute` (0-59)
- `.second` (0-59)
- `.ms` (0-999)

## Arithmetic and Comparison

Dates support addition/subtraction of days and comparison against other dates.

```xcx
date: tomorrow = some_date + 1;
date: yesterday = some_date - 1;
i: days_between = christmas - halloween;  --- Result in integer days
b: is_before = christmas < new_year;
```

## Formatting

```xcx
s: s1 = now.format();                    --- Default: "YYYY-MM-DD HH:mm:ss"
s: s2 = now.format("DD/MM/YYYY HH:mm");  --- Custom output
```

**Tokens:** `YYYY` (Year), `MM` (Month 01-12), `DD` (Day 01-31), `HH` (Hour 00-23), `mm` (Minute), `ss` (Second), `SSS` or `ms` (Milliseconds), `M` and `D` (No leading zero).

## SQL and JSON

SQL parameters and JSON serialization represent dates as UTC text in
`YYYY-MM-DD HH:mm:ss.SSS` format. Milliseconds are preserved. Typed database
`fetch()` and `query()` restore native dates; raw queries return the stored
text. SQL date/time text without fractions, date-only UTC text and RFC3339
timestamps are accepted on typed reads. Invalid stored dates raise `R403`.
