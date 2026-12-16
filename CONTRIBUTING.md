# Contributing to XCX

## Project status

XCX is currently developed entirely by Heisenberg7312, solo - this is
my first project of this scale, and I'd rather keep control over
the core for now instead of opening it up more broadly. Development
on `/src` (VM, JIT, compiler) happens in batches aligned with
releases, not granular day to day commits. Automated native tests and
release packaging are described in [the CI guide](tools/release/README.md).
External code review and per-feature branching are not part of the current
development process.

## What I'm accepting

- **Documentation** - fixes, additions, translations, examples
- **Bug reports** - open an issue
- **Feature proposals / discussion** - ideas are welcome
- **Tests and benchmarks** - if you want to add coverage

## What I'm not accepting yet

- **Pull requests to `/src`** - I develop the core (VM, JIT, compiler)
  myself, at my own pace and workflow. PRs here would likely conflict
  with the next release before I can merge them, so to save both of
  us the frustration, I'm not accepting them right now.

Thanks for the interest either way.

## Diagnostic reference

Add diagnostic entries in [`lib/explainer/src/errors.xcx`](lib/explainer/src/errors.xcx),
inside `buildRegistry()`. Each entry uses the format
`CODE|TITLE|SERIES|EXPLANATION|EXAMPLE`. Look up the code with `xcx doc <CODE>`
to check the rendered title, explanation and example.
