# Standalone `zlimb` tooling. Run `just --list` for the public surface.

set shell := ["bash", "-uc"]

_default:
    @just --list --unsorted

# Verify required tools and toolchains are installed on this node.
doctor:
    @scripts/checks.sh doctor

# Run the test suite.
test *ARGS:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ $# -eq 0 ]] && command -v cargo-nextest >/dev/null 2>&1; then
        cargo nextest run --all-features
        cargo test --doc --all-features
    else
        cargo test --all-features "$@"
    fi

# Run PR validation gate (`all`), or one check (lint, doc, deps, features, coverage, coverage-lcov, coverage-html, msrv, cross, package).
validate CHECK="all":
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{CHECK}}" in
        all)
            just validate lint
            just validate deps
            just validate doc
            just validate features
            just validate coverage
            just validate msrv
            echo "zlimb: validated"
            ;;
        lint)
            cargo fmt --all --check
            cargo clippy --all-targets --all-features -- -D warnings
            cargo clippy --all-targets --no-default-features -- -D warnings
            ;;
        doc)
            RUSTDOCFLAGS="-D warnings" cargo doc --all-features --no-deps
            ;;
        deps)
            scripts/checks.sh deps
            ;;
        features)
            cargo test --no-default-features
            cargo test --all-features
            ;;
        coverage)
            scripts/coverage.sh run
            ;;
        coverage-lcov)
            scripts/coverage.sh lcov
            ;;
        coverage-html)
            scripts/coverage.sh html
            ;;
        msrv)
            scripts/checks.sh msrv
            ;;
        cross)
            cargo build --target aarch64-unknown-linux-gnu --no-default-features
            cargo build --target wasm32-unknown-unknown --no-default-features
            ;;
        package)
            scripts/checks.sh package
            ;;
        *)
            printf 'validate: unknown check "%s"\n' "{{CHECK}}" >&2
            printf 'valid checks: all lint doc deps features coverage coverage-lcov coverage-html msrv cross package\n' >&2
            exit 2
            ;;
    esac

# Format the crate in place.
fmt:
    cargo fmt --all

# Run crate benchmarks (`just bench help` for modes; run under `etale-bench`).
bench MODE="help" *ARGS:
    @scripts/bench.sh "{{MODE}}" {{ARGS}}
