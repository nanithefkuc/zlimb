#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/common.sh"

ignore_args() {
    if [[ -n "${COV_IGNORE}" ]]; then
        printf '%s\n' "--ignore-filename-regex" "${COV_IGNORE}"
    fi
}

cover_runs() {
    local run=(cargo llvm-cov --no-report)
    if command -v cargo-nextest >/dev/null 2>&1; then
        run=(cargo llvm-cov nextest --no-report --no-tests=warn)
    fi
    cargo llvm-cov clean --profraw-only
    "${run[@]}" --all-features
    "${run[@]}" --no-default-features
}

cmd="${1:-run}"
shift || true

case "${cmd}" in
    run)
        cover_runs
        mapfile -t ignore < <(ignore_args)
        cargo llvm-cov report --summary-only --fail-under-lines "${COV_MIN}" "${ignore[@]}"
        ;;
    lcov)
        cover_runs
        mapfile -t ignore < <(ignore_args)
        cargo llvm-cov report --fail-under-lines "${COV_MIN}" --lcov --output-path coverage.lcov "${ignore[@]}"
        ;;
    html)
        cover_runs
        mapfile -t ignore < <(ignore_args)
        cargo llvm-cov report --html "${ignore[@]}"
        echo "target/llvm-cov/html/index.html"
        ;;
    *)
        printf 'coverage.sh: unknown command "%s"\n' "${cmd}" >&2
        exit 2
        ;;
esac
