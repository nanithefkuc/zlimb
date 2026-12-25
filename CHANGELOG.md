# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and releases follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-25

### Added

- Initial `no_std`, zero-dependency, safe fixed-width integer foundation:
  - `Uint<const L: usize>` unsigned fixed-width integers over uniform
    little-endian `[u64; L]` storage for every `L >= 2`.
  - `Sint<const L: usize>` two's-complement signed fixed-width integers over
    uniform little-endian `[u64; L]` storage for every `L >= 2`.
  - Stateless `const fn` limb primitives in `limb` (`adc`, `sbb`, `mac`,
    `widening_mul`, carry-chain array helpers, and slice schoolbook multiply).
  - Single-pass checked division (`checked_div_rem`, truncating and floor
    signed variants), verified narrowing exact division (`checked_div_exact`,
    `checked_div_exact_narrow`), `isqrt`, `gcd`, widening multiply and
    word-multiply with carry, checked primitive and width conversions,
    little-endian byte conversions, IEEE-754 round-to-nearest-ties-to-even
    `to_f64_lossy`, and allocation-free canonical decimal `Display`.

### Changed

- Optimized `Uint::widening_square` (symmetric triangular doubling),
  `limb::div_rem_word` (active-limb fast paths), `checked_div_exact_narrow`
  (single-pass verified Hensel lifting), `isqrt` (precision-doubling Newton
  bootstrap for wide widths), and allocation-free decimal `Display` (2-by-1
  reciprocal chunking with a 2-digit lookup table); refreshed `BENCHMARKS.md`.
- Removed the in-tree GMP C comparison harness per ecosystem copyleft policy
  (`U5`, `B4`).
- Refined `Uint::widening_square` into provably in-bounds, branchless phases
  (eliminating bounds checks and carry-compare chains), narrowed exact/word
  division helpers, and improved wide `isqrt` convergence.
  [#3](https://github.com/nanithefkuc/zlimb/issues/3).

[Unreleased]: https://github.com/nanithefkuc/zlimb/compare/v0.1.0...v0
[0.1.0]: https://github.com/nanithefkuc/zlimb/releases/tag/v0.1.0
