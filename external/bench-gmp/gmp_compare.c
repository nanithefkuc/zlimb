/*
 * Standalone external GMP `mpn` comparison harness for `zlimb`.
 *
 * Repository-only tooling outside Cargo's build and published package graph
 * (GMP is LGPL-3.0+/GPL-2.0+ and never links into `zlimb`).
 *
 * Build (on compute node):
 *   gcc -O3 -march=native -DNDEBUG external/bench-gmp/gmp_compare.c -lgmp -o target/gmp-compare
 * Run (pinned to an isolated core with ASLR disabled):
 *   setarch -R taskset -c "$ETALE_CORE" target/gmp-compare
 */

#define _POSIX_C_SOURCE 200809L

#include <gmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define BATCH 64
#define ROUNDS 11

static volatile uint64_t sink = 0;

typedef struct {
    uint64_t state;
} SplitMix64;

static inline uint64_t sm_next(SplitMix64 *rng) {
    rng->state += UINT64_C(0x9e3779b97f4a7c15);
    uint64_t z = rng->state;
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31);
}

static void sm_limbs(SplitMix64 *rng, mp_limb_t *out, size_t n) {
    for (size_t i = 0; i < n; i++) {
        out[i] = (mp_limb_t)sm_next(rng);
    }
}

static inline uint64_t now_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC_RAW, &ts);
    return (uint64_t)ts.tv_sec * UINT64_C(1000000000) + (uint64_t)ts.tv_nsec;
}

static int cmp_double(const void *a, const void *b) {
    double da = *(const double *)a;
    double db = *(const double *)b;
    return (da > db) - (da < db);
}

static mp_size_t active_limbs(const mp_limb_t *a, size_t n) {
    while (n > 0 && a[n - 1] == 0) {
        n--;
    }
    return (mp_size_t)n;
}

static unsigned ctz_limbs(const mp_limb_t *a, size_t n) {
    for (size_t i = 0; i < n; i++) {
        if (a[i] != 0) {
            return (unsigned)(i * 64 + (size_t)__builtin_ctzll(a[i]));
        }
    }
    return (unsigned)(n * 64);
}

static void shr_limbs(mp_limb_t *dst, const mp_limb_t *src, size_t n, unsigned bits) {
    memset(dst, 0, n * sizeof(mp_limb_t));
    if (bits >= n * 64) {
        return;
    }
    size_t limb_shift = bits / 64;
    unsigned bit_shift = bits % 64;
    if (bit_shift == 0) {
        memcpy(dst, src + limb_shift, (n - limb_shift) * sizeof(mp_limb_t));
    } else {
        mpn_rshift(dst, src + limb_shift, (mp_size_t)(n - limb_shift), bit_shift);
    }
}

static void shl_limbs(mp_limb_t *dst, const mp_limb_t *src, size_t n, unsigned bits) {
    memset(dst, 0, n * sizeof(mp_limb_t));
    if (bits >= n * 64) {
        return;
    }
    size_t limb_shift = bits / 64;
    unsigned bit_shift = bits % 64;
    if (bit_shift == 0) {
        memcpy(dst + limb_shift, src, (n - limb_shift) * sizeof(mp_limb_t));
    } else {
        mpn_lshift(dst + limb_shift, src, (mp_size_t)(n - limb_shift), bit_shift);
    }
}

/* General unsigned GCD via GMP mpn_gcd (handles even inputs and arbitrary order). */
static void gmp_uint_gcd(mp_limb_t *out, const mp_limb_t *a, const mp_limb_t *b, size_t L) {
    memset(out, 0, L * sizeof(mp_limb_t));
    mp_size_t an = active_limbs(a, L);
    mp_size_t bn = active_limbs(b, L);
    if (an == 0) {
        memcpy(out, b, L * sizeof(mp_limb_t));
        return;
    }
    if (bn == 0) {
        memcpy(out, a, L * sizeof(mp_limb_t));
        return;
    }
    unsigned tza = ctz_limbs(a, L);
    unsigned tzb = ctz_limbs(b, L);
    unsigned shift = tza < tzb ? tza : tzb;

    mp_limb_t ua[32], vb[32], gp[32];
    shr_limbs(ua, a, L, tza);
    shr_limbs(vb, b, L, tzb);
    mp_size_t un = active_limbs(ua, L);
    mp_size_t vn = active_limbs(vb, L);

    /* mpn_gcd requires un >= vn and v odd (both ua and vb are odd here). */
    mp_size_t gn;
    memset(gp, 0, L * sizeof(mp_limb_t));
    if (un > vn || (un == vn && mpn_cmp(ua, vb, un) >= 0)) {
        gn = mpn_gcd(gp, ua, un, vb, vn);
    } else {
        gn = mpn_gcd(gp, vb, vn, ua, un);
    }
    (void)gn;
    shl_limbs(out, gp, L, shift);
}

static void bench_unsigned_suite(size_t L, const char *label) {
    /* 1. checked_add */
    {
        SplitMix64 rng = { UINT64_C(0x1111222233334444) ^ (uint64_t)L };
        mp_limb_t a[BATCH][16], b[BATCH][16];
        for (size_t i = 0; i < BATCH; i++) {
            sm_limbs(&rng, a[i], L);
            sm_limbs(&rng, b[i], L);
            a[i][L - 1] &= UINT64_MAX >> 1;
            b[i][L - 1] &= UINT64_MAX >> 1;
        }
        const size_t iters = 200000;
        double times[ROUNDS];
        uint64_t acc = 0;
        for (int r = -1; r < ROUNDS; r++) {
            uint64_t t0 = now_ns();
            uint64_t local = 0;
            mp_limb_t sum[16];
            for (size_t it = 0; it < iters; it++) {
                for (size_t i = 0; i < BATCH; i++) {
                    mp_limb_t carry = mpn_add_n(sum, a[i], b[i], (mp_size_t)L);
                    if (carry == 0) {
                        local ^= sum[0] ^ sum[L - 1];
                    }
                }
            }
            uint64_t dt = now_ns() - t0;
            acc = local;
            if (r >= 0) {
                times[r] = (double)dt / (double)(iters * BATCH);
            }
        }
        sink ^= acc;
        qsort(times, ROUNDS, sizeof(double), cmp_double);
        printf("checked_add/%s,gmp-mpn,%.3f,0x%016llx\n",
               label, times[ROUNDS / 2], (unsigned long long)acc);
    }

    /* 2. widening_mul */
    {
        SplitMix64 rng = { UINT64_C(0x2222333344445555) ^ (uint64_t)L };
        mp_limb_t a[BATCH][16], b[BATCH][16];
        for (size_t i = 0; i < BATCH; i++) {
            sm_limbs(&rng, a[i], L);
            sm_limbs(&rng, b[i], L);
        }
        const size_t iters = (L <= 4) ? 80000 : (L <= 8 ? 25000 : 8000);
        double times[ROUNDS];
        uint64_t acc = 0;
        for (int r = -1; r < ROUNDS; r++) {
            uint64_t t0 = now_ns();
            uint64_t local = 0;
            mp_limb_t prod[32];
            for (size_t it = 0; it < iters; it++) {
                for (size_t i = 0; i < BATCH; i++) {
                    mpn_mul_n(prod, a[i], b[i], (mp_size_t)L);
                    local ^= prod[0] ^ prod[2 * L - 1];
                }
            }
            uint64_t dt = now_ns() - t0;
            acc = local;
            if (r >= 0) {
                times[r] = (double)dt / (double)(iters * BATCH);
            }
        }
        sink ^= acc;
        qsort(times, ROUNDS, sizeof(double), cmp_double);
        printf("widening_mul/%s,gmp-mpn,%.3f,0x%016llx\n",
               label, times[ROUNDS / 2], (unsigned long long)acc);
    }

    /* 3. div_rem (L-limb / (L/2)-limb) */
    {
        SplitMix64 rng = { UINT64_C(0x3333444455556666) ^ (uint64_t)L };
        size_t half = L / 2;
        mp_limb_t a[BATCH][16], b[BATCH][16];
        for (size_t i = 0; i < BATCH; i++) {
            sm_limbs(&rng, a[i], L);
            a[i][L - 1] |= UINT64_C(1) << 62;
            memset(b[i], 0, L * sizeof(mp_limb_t));
            for (size_t k = 0; k < half; k++) {
                b[i][k] = sm_next(&rng);
            }
            b[i][half - 1] |= UINT64_C(1) << 61;
        }
        const size_t iters = (L <= 4) ? 20000 : (L <= 8 ? 8000 : 3000);
        double times[ROUNDS];
        uint64_t acc = 0;
        for (int r = -1; r < ROUNDS; r++) {
            uint64_t t0 = now_ns();
            uint64_t local = 0;
            mp_limb_t q[16], rem[16];
            for (size_t it = 0; it < iters; it++) {
                for (size_t i = 0; i < BATCH; i++) {
                    mpn_tdiv_qr(q, rem, 0, a[i], (mp_size_t)L, b[i], (mp_size_t)half);
                    local ^= q[0] ^ rem[0];
                }
            }
            uint64_t dt = now_ns() - t0;
            acc = local;
            if (r >= 0) {
                times[r] = (double)dt / (double)(iters * BATCH);
            }
        }
        sink ^= acc;
        qsort(times, ROUNDS, sizeof(double), cmp_double);
        printf("div_rem/%s,gmp-mpn,%.3f,0x%016llx\n",
               label, times[ROUNDS / 2], (unsigned long long)acc);
    }

    /* 4. isqrt (mpn_sqrtrem) */
    {
        SplitMix64 rng = { UINT64_C(0x4444555566667777) ^ (uint64_t)L };
        mp_limb_t a[BATCH][16];
        for (size_t i = 0; i < BATCH; i++) {
            sm_limbs(&rng, a[i], L);
        }
        const size_t iters = (L <= 4) ? 15000 : (L <= 8 ? 6000 : 2000);
        double times[ROUNDS];
        uint64_t acc = 0;
        for (int r = -1; r < ROUNDS; r++) {
            uint64_t t0 = now_ns();
            uint64_t local = 0;
            mp_limb_t root[16];
            for (size_t it = 0; it < iters; it++) {
                for (size_t i = 0; i < BATCH; i++) {
                    mp_size_t an = active_limbs(a[i], L);
                    if (an == 0) {
                        root[0] = 0;
                    } else {
                        mpn_sqrtrem(root, NULL, a[i], an);
                    }
                    local ^= root[0];
                }
            }
            uint64_t dt = now_ns() - t0;
            acc = local;
            if (r >= 0) {
                times[r] = (double)dt / (double)(iters * BATCH);
            }
        }
        sink ^= acc;
        qsort(times, ROUNDS, sizeof(double), cmp_double);
        printf("isqrt/%s,gmp-mpn,%.3f,0x%016llx\n",
               label, times[ROUNDS / 2], (unsigned long long)acc);
    }

    /* 5. gcd */
    {
        SplitMix64 rng = { UINT64_C(0x5555666677778888) ^ (uint64_t)L };
        mp_limb_t a[BATCH][16], b[BATCH][16];
        for (size_t i = 0; i < BATCH; i++) {
            sm_limbs(&rng, a[i], L);
            sm_limbs(&rng, b[i], L);
        }
        const size_t iters = (L <= 2) ? 2500 : (L <= 4 ? 1000 : (L <= 8 ? 400 : 120));
        double times[ROUNDS];
        uint64_t acc = 0;
        for (int r = -1; r < ROUNDS; r++) {
            uint64_t t0 = now_ns();
            uint64_t local = 0;
            mp_limb_t g[16];
            for (size_t it = 0; it < iters; it++) {
                for (size_t i = 0; i < BATCH; i++) {
                    gmp_uint_gcd(g, a[i], b[i], L);
                    local ^= g[0];
                }
            }
            uint64_t dt = now_ns() - t0;
            acc = local;
            if (r >= 0) {
                times[r] = (double)dt / (double)(iters * BATCH);
            }
        }
        sink ^= acc;
        qsort(times, ROUNDS, sizeof(double), cmp_double);
        printf("gcd/%s,gmp-mpn,%.3f,0x%016llx\n",
               label, times[ROUNDS / 2], (unsigned long long)acc);
    }
}

static void bench_div_exact_narrow(size_t L, size_t N, const char *label) {
    SplitMix64 rng = { UINT64_C(0x6666777788889999) ^ (uint64_t)L };
    mpz_t nz[BATCH], dz[BATCH], qz;
    mpz_init2(qz, (mp_bitcnt_t)(L * 64));

    for (size_t i = 0; i < BATCH; i++) {
        mp_limb_t q[8], dn[8], prod[16];
        sm_limbs(&rng, q, N);
        sm_limbs(&rng, dn, N);
        if (active_limbs(dn, N) == 0) {
            dn[0] = 3;
        } else if (i % 2 == 0) {
            dn[0] |= 1;
        } else {
            mp_limb_t shifted[8];
            shl_limbs(shifted, dn, N, 3);
            shifted[0] |= 8;
            memcpy(dn, shifted, N * sizeof(mp_limb_t));
        }
        memset(prod, 0, L * sizeof(mp_limb_t));
        mpn_mul_n(prod, q, dn, (mp_size_t)N);
        mpz_init2(nz[i], (mp_bitcnt_t)(L * 64));
        mpz_init2(dz[i], (mp_bitcnt_t)(N * 64));
        mpz_import(nz[i], L, -1, sizeof(mp_limb_t), 0, 0, prod);
        mpz_import(dz[i], N, -1, sizeof(mp_limb_t), 0, 0, dn);
    }

    const size_t iters = (L <= 4) ? 40000 : (L <= 8 ? 15000 : 5000);
    double times[ROUNDS];
    uint64_t acc = 0;
    for (int r = -1; r < ROUNDS; r++) {
        uint64_t t0 = now_ns();
        uint64_t local = 0;
        for (size_t it = 0; it < iters; it++) {
            for (size_t i = 0; i < BATCH; i++) {
                /* NOTE: mpz_divexact is UNVERIFIED (assumes exact divisibility). */
                mpz_divexact(qz, nz[i], dz[i]);
                local ^= (uint64_t)mpz_getlimbn(qz, 0);
            }
        }
        uint64_t dt = now_ns() - t0;
        acc = local;
        if (r >= 0) {
            times[r] = (double)dt / (double)(iters * BATCH);
        }
    }
    sink ^= acc;
    qsort(times, ROUNDS, sizeof(double), cmp_double);
    printf("div_exact_narrow/%s,gmp-mpz-unverified,%.3f,0x%016llx\n",
           label, times[ROUNDS / 2], (unsigned long long)acc);

    mpz_clear(qz);
    for (size_t i = 0; i < BATCH; i++) {
        mpz_clear(nz[i]);
        mpz_clear(dz[i]);
    }
}

static void bench_display_dec(size_t L, uint64_t seed, const char *label) {
    SplitMix64 rng = { seed };
    mp_limb_t vals[BATCH][16];
    for (size_t i = 0; i < BATCH; i++) {
        sm_limbs(&rng, vals[i], L);
    }
    const size_t iters = (L <= 4) ? 10000 : 2000;
    double times[ROUNDS];
    uint64_t acc = 0;
    for (int r = -1; r < ROUNDS; r++) {
        uint64_t t0 = now_ns();
        uint64_t local = 0;
        mp_limb_t tmp[16];
        unsigned char buf[512];
        for (size_t it = 0; it < iters; it++) {
            for (size_t i = 0; i < BATCH; i++) {
                memcpy(tmp, vals[i], L * sizeof(mp_limb_t));
                mp_size_t n = active_limbs(tmp, L);
                size_t len;
                if (n == 0) {
                    buf[0] = '0';
                    len = 1;
                } else {
                    len = mpn_get_str(buf, 10, tmp, n);
                    size_t start = 0;
                    while (start + 1 < len && buf[start] == 0) {
                        start++;
                    }
                    for (size_t k = start; k < len; k++) {
                        buf[k - start] = (unsigned char)(buf[k] + '0');
                    }
                    len -= start;
                }
                uint64_t h = UINT64_C(0xcbf29ce484222325);
                for (size_t k = 0; k < len; k++) {
                    h ^= (uint64_t)buf[k];
                    h *= UINT64_C(0x0100000001b3);
                }
                local ^= h;
            }
        }
        uint64_t dt = now_ns() - t0;
        acc = local;
        if (r >= 0) {
            times[r] = (double)dt / (double)(iters * BATCH);
        }
    }
    sink ^= acc;
    qsort(times, ROUNDS, sizeof(double), cmp_double);
    printf("display_dec/%s,gmp-mpn,%.3f,0x%016llx\n",
           label, times[ROUNDS / 2], (unsigned long long)acc);
}

int main(void) {
    printf("gmp_version=%s\n", gmp_version);
    printf("benchmark,impl,median_ns_per_op,checksum\n");
    bench_unsigned_suite(2, "L2_128b");
    bench_unsigned_suite(4, "L4_256b");
    bench_unsigned_suite(8, "L8_512b");
    bench_unsigned_suite(16, "L16_1024b");
    bench_div_exact_narrow(4, 2, "L4_to_L2");
    bench_div_exact_narrow(8, 4, "L8_to_L4");
    bench_div_exact_narrow(16, 8, "L16_to_L8");
    bench_display_dec(4, UINT64_C(0x9999aaaabbbbcccc), "L4_256b");
    bench_display_dec(16, UINT64_C(0xaaaabbbbccccdddd), "L16_1024b");
    return 0;
}
