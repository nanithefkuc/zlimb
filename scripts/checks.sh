#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/common.sh"

cmd="${1:-doctor}"
shift || true

case "${cmd}" in
    doctor)
        status=0
        check() {
            if "${@:2}" >/dev/null 2>&1; then
                printf '  ok      %s\n' "$1"
            else
                printf '  MISSING %s\n' "$1"
                status=1
            fi
        }
        echo "${CRATE} tooling:"
        check "just"                      just --version
        check "cargo"                     cargo --version
        check "rustfmt"                   cargo fmt --version
        check "clippy"                    cargo clippy --version
        check "cargo-llvm-cov"            cargo llvm-cov --version
        check "msrv toolchain ${MSRV}"    rustup run "${MSRV}" cargo --version
        check "taskset"                   taskset --version
        printf '  n/a     nightly miri (library forbids unsafe)\n'
        core="${ETALE_CORE:-${FEC_GOLDEN_CORE:-}}"
        if [[ -n "${core}" ]]; then
            printf '  ok      ETALE_CORE=%s\n' "${core}"
        else
            printf '  unset   ETALE_CORE (set automatically on compute nodes)\n'
        fi
        exit "${status}"
        ;;
    deps)
        tree=$(cargo tree -e normal --all-features --depth 1 --prefix none 2>/dev/null) || {
            echo "cargo tree could not resolve --all-features" >&2
            exit 1
        }
        found=$(echo "${tree}" | awk 'NF {print $1}' | sed 's/^[^a-zA-Z0-9_-]*//' | grep -v "^${CRATE}$" || true)
        if [[ -n "${found}" ]]; then
            echo "unapproved runtime dependencies (zlimb must have zero runtime deps):" >&2
            echo "${found}" >&2
            exit 1
        fi
        echo "runtime dependency set is empty (zero dependencies verified)"
        ;;
    msrv)
        cargo +"${MSRV}" check --lib --no-default-features
        cargo +"${MSRV}" check --lib --all-features
        # Const-eval smoke test on MSRV 1.89 without long_running_const_eval allows.
        cargo +"${MSRV}" test --test const_eval --no-default-features
        ;;
    package)
        scratch=$(mktemp -d /tmp/zlimb-package-check.XXXXXXXX)
        trap 'rm -rf "${scratch}"' EXIT
        mkdir "${scratch}/source" "${scratch}/package"
        tar --exclude=.git --exclude=target --exclude=.lucid -cf - . | tar -xf - -C "${scratch}/source"
        (cd "${scratch}/source" && cargo package --allow-dirty --no-verify)
        archives=("${scratch}/source/target/package/"*.crate)
        [[ "${#archives[@]}" -eq 1 ]] || { printf 'package_archive_count count=%s\n' "${#archives[@]}" >&2; exit 1; }
        if tar -tf "${archives[0]}" | grep -qE '/(external|scripts|\.github)/'; then
            echo "package-check: repository tooling leaked into the archive" >&2
            exit 1
        fi
        tar -xf "${archives[0]}" -C "${scratch}/package"
        (
            cd "${scratch}/package"/*
            cargo +"${MSRV}" check --lib --no-default-features
            cargo +"${MSRV}" test --test const_eval --no-default-features
        )
        ;;
    *)
        printf 'checks.sh: unknown command "%s"\n' "${cmd}" >&2
        exit 2
        ;;
esac
