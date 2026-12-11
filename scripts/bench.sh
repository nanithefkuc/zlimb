#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/common.sh"

pin_command() {
    local core
    core=$(resolve_bench_core || true)
    if [[ -n "${core}" ]]; then
        PIN=(taskset -c "${core}")
        echo "pinned to core ${core}"
    else
        PIN=()
        echo "warning: ETALE_CORE unset; the run is not core-pinned" >&2
    fi
}

run_criterion() {
    local name="$1"
    shift
    local select=()
    pin_command
    [[ -n "${name}" ]] && select=(--bench "${name}")
    "${PIN[@]}" cargo bench --all-features "${select[@]}" -- "$@"
}

mode="${1:-help}"
shift || true

case "${mode}" in
    help|-h|--help)
        cat <<'EOF'
Usage: just bench <mode> [args...]

Modes:
  save [name] [args...]           Save Criterion baseline (`before`)
  compare [name] [args...]        Compare against Criterion baseline (`before`)
  run [name] [args...]            Run a bench target with raw Criterion args
EOF
        ;;
    save)
        name="${1:-}"
        [[ $# -gt 0 ]] && shift
        run_criterion "${name}" --save-baseline before "$@"
        ;;
    compare)
        name="${1:-}"
        [[ $# -gt 0 ]] && shift
        run_criterion "${name}" --baseline before "$@"
        ;;
    run)
        name="${1:-}"
        [[ $# -gt 0 ]] && shift
        run_criterion "${name}" "$@"
        ;;
    *)
        printf 'bench.sh: unknown mode "%s" (run `just bench help`)\n' "${mode}" >&2
        exit 2
        ;;
esac
