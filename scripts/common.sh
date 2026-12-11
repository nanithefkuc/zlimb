#!/usr/bin/env bash
# Shared configuration constants for zlimb tooling scripts.

CRATE="zlimb"
MSRV="1.89"
COV_MIN="95"
COV_IGNORE=""

resolve_bench_core() {
    local core="${ETALE_CORE:-${FEC_GOLDEN_CORE:-}}"
    if [[ -n "${core}" ]]; then
        export ETALE_CORE="${core}"
        printf '%s\n' "${core}"
    fi
}
