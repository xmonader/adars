#!/usr/bin/env python3
"""Generate tests/data/wide_decimal_cases.txt: exact expected results for
WideDecimal mul/div/convert, computed with Python's big integers. The test
in tests/wide_decimal.rs reads it. Rerun after changing COMBOS (keep it in
step with the test's `combos!` list).

Line format: op case a b trunc round
  op    mul | div | conv
  case  index into the test's combo list
  a, b  raw values (b is 0 for conv)
  trunc, round  expected raw, or "O" (overflow) / "Z" (division by zero)
"""
import random
from pathlib import Path

# (D1, S1, D2, S2, D3, S3), same order as the test.
COMBOS = [
    (36, 24, 36, 24, 36, 24),
    (38, 18, 38, 18, 38, 18),
    (36, 24, 20, 4, 36, 24),
    (38, 38, 38, 38, 38, 38),
    (38, 0, 38, 38, 38, 0),
    (38, 0, 38, 0, 38, 0),
    (38, 18, 36, 24, 38, 38),
    (20, 4, 38, 30, 38, 2),
]

def q(n, d, rnd):
    """|n|/|d| truncated or rounded half away from zero, with sign."""
    neg = (n < 0) != (d < 0)
    a, b = abs(n), abs(d)
    r = a // b
    if rnd and 2 * (a % b) >= b:
        r += 1
    return -r if neg else r

def fit(v, digits):
    return str(v) if abs(v) < 10**digits else "O"

def mul(a, s1, b, s2, d3, s3, rnd):
    p = a * b
    f = s1 + s2
    v = p * 10 ** (s3 - f) if s3 >= f else q(p, 10 ** (f - s3), rnd)
    return fit(v, d3)

def div(a, s1, b, s2, d3, s3, rnd):
    if b == 0:
        return "Z"
    e = s2 + s3 - s1
    v = q(a * 10**e, b, rnd) if e >= 0 else q(a, b * 10**-e, rnd)
    return fit(v, d3)

def conv(a, s1, d2, s2, rnd):
    v = a * 10 ** (s2 - s1) if s2 >= s1 else q(a, 10 ** (s1 - s2), rnd)
    return fit(v, d2)

def raw(rng, digits):
    lim = 10**digits - 1
    k = rng.randrange(8)
    if k == 0:
        return rng.choice([0, 1, -1, lim, -lim])
    if k < 4:  # a random number of digits, so small values show up too
        n = rng.randint(1, digits)
        return rng.choice([1, -1]) * rng.randint(0, 10**n - 1)
    return rng.randint(-lim, lim)

def main():
    rng = random.Random(0xADA)
    out = []
    for i, (d1, s1, d2, s2, d3, s3) in enumerate(COMBOS):
        for _ in range(60):
            a, b = raw(rng, d1), raw(rng, d2)
            for op, f in (("mul", mul), ("div", div)):
                out.append(f"{op} {i} {a} {b} {f(a, s1, b, s2, d3, s3, False)} {f(a, s1, b, s2, d3, s3, True)}")
            # convert the first operand into the result type
            out.append(f"conv {i} {a} 0 {conv(a, s1, d3, s3, False)} {conv(a, s1, d3, s3, True)}")
    path = Path(__file__).resolve().parent.parent / "tests/data/wide_decimal_cases.txt"
    path.write_text("\n".join(out) + "\n")
    print(f"wrote {len(out)} cases to {path}")

main()
