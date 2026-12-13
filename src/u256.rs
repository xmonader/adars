//! A minimal unsigned 256-bit integer for [`WideDecimal`](crate::WideDecimal)
//! products and quotients. Only what the decimal code needs, all `const`.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct U256 {
    pub(crate) hi: u128,
    pub(crate) lo: u128,
}

const LOW: u128 = u64::MAX as u128;

impl U256 {
    pub(crate) const ZERO: Self = Self { hi: 0, lo: 0 };

    pub(crate) const fn from_u128(lo: u128) -> Self {
        Self { hi: 0, lo }
    }

    /// The value as a `u128`, if it fits.
    pub(crate) const fn to_u128(self) -> Option<u128> {
        if self.hi == 0 { Some(self.lo) } else { None }
    }

    /// The full product of two `u128`s. Never overflows.
    pub(crate) const fn mul_u128(a: u128, b: u128) -> Self {
        let (a1, a0) = (a >> 64, a & LOW);
        let (b1, b0) = (b >> 64, b & LOW);
        let p00 = a0 * b0;
        let p01 = a0 * b1;
        let p10 = a1 * b0;
        let p11 = a1 * b1;
        // Each term is below 2^64, so the sum is below 3 * 2^64.
        let mid = (p00 >> 64) + (p01 & LOW) + (p10 & LOW);
        Self {
            hi: p11 + (p01 >> 64) + (p10 >> 64) + (mid >> 64),
            lo: (p00 & LOW) | ((mid & LOW) << 64),
        }
    }

    /// `self × m` for `m < 2^64`, or `None` on overflow.
    pub(crate) const fn checked_mul_small(self, m: u64) -> Option<Self> {
        let low = Self::mul_u128(self.lo, m as u128);
        let Some(hi) = self.hi.checked_mul(m as u128) else {
            return None;
        };
        match hi.checked_add(low.hi) {
            Some(hi) => Some(Self { hi, lo: low.lo }),
            None => None,
        }
    }

    /// `10^n`, or `None` past `2^256`.
    pub(crate) const fn pow10(n: u32) -> Option<Self> {
        Self::from_u128(1).checked_mul_pow10(n)
    }

    /// `self × 10^n`, or `None` on overflow.
    pub(crate) const fn checked_mul_pow10(self, n: u32) -> Option<Self> {
        let mut r = self;
        let mut i = 0;
        while i < n {
            r = match r.checked_mul_small(10) {
                Some(v) => v,
                None => return None,
            };
            i += 1;
        }
        Some(r)
    }

    #[cfg(test)]
    pub(crate) const fn is_zero(self) -> bool {
        self.hi == 0 && self.lo == 0
    }

    pub(crate) const fn ge(self, rhs: Self) -> bool {
        self.hi > rhs.hi || (self.hi == rhs.hi && self.lo >= rhs.lo)
    }

    /// `self - rhs`; requires `self >= rhs`.
    const fn sub(self, rhs: Self) -> Self {
        let (lo, borrow) = self.lo.overflowing_sub(rhs.lo);
        Self {
            hi: self.hi - rhs.hi - borrow as u128,
            lo,
        }
    }

    /// `self + 1`; requires no overflow.
    pub(crate) const fn inc(self) -> Self {
        let (lo, carry) = self.lo.overflowing_add(1);
        Self {
            hi: self.hi + carry as u128,
            lo,
        }
    }

    /// `2 × self`, or `None` on overflow.
    pub(crate) const fn checked_double(self) -> Option<Self> {
        if self.hi >> 127 != 0 {
            return None;
        }
        Some(Self {
            hi: (self.hi << 1) | (self.lo >> 127),
            lo: self.lo << 1,
        })
    }

    const fn bit(self, i: u32) -> bool {
        if i >= 128 {
            (self.hi >> (i - 128)) & 1 == 1
        } else {
            (self.lo >> i) & 1 == 1
        }
    }

    const fn set_bit(self, i: u32) -> Self {
        if i >= 128 {
            Self {
                hi: self.hi | (1 << (i - 128)),
                lo: self.lo,
            }
        } else {
            Self {
                hi: self.hi,
                lo: self.lo | (1 << i),
            }
        }
    }

    const fn bits(self) -> u32 {
        if self.hi != 0 {
            256 - self.hi.leading_zeros()
        } else {
            128 - self.lo.leading_zeros()
        }
    }

    /// Quotient and remainder. `d` must be nonzero and below `2^255`.
    pub(crate) const fn div_rem(self, d: Self) -> (Self, Self) {
        if self.hi == 0 && d.hi == 0 {
            return (
                Self::from_u128(self.lo / d.lo),
                Self::from_u128(self.lo % d.lo),
            );
        }
        // Shift-subtract long division. `r < d < 2^255` throughout, so
        // doubling `r` cannot overflow.
        let mut q = Self::ZERO;
        let mut r = Self::ZERO;
        let mut i = self.bits();
        while i > 0 {
            i -= 1;
            r = Self {
                hi: (r.hi << 1) | (r.lo >> 127),
                lo: (r.lo << 1) | self.bit(i) as u128,
            };
            if r.ge(d) {
                r = r.sub(d);
                q = q.set_bit(i);
            }
        }
        (q, r)
    }

    /// `self / d`, truncated or rounded half up (the caller applies the
    /// sign, which makes it half away from zero). `d` as in [`div_rem`].
    pub(crate) const fn div(self, d: Self, round: bool) -> Self {
        let (q, r) = self.div_rem(d);
        if round {
            // `r < d < 2^255`, so doubling it fits.
            if let Some(r2) = r.checked_double() {
                if r2.ge(d) {
                    return q.inc();
                }
            }
        }
        q
    }
}

#[cfg(test)]
mod tests {
    use super::U256;

    #[test]
    fn mul_and_div_agree_with_u128() {
        let samples = [
            0u128,
            1,
            7,
            u64::MAX as u128,
            u64::MAX as u128 + 1,
            10u128.pow(19),
            10u128.pow(38) - 1,
            u128::MAX,
        ];
        for &a in &samples {
            for &b in &samples {
                let p = U256::mul_u128(a, b);
                if let Some(v) = a.checked_mul(b) {
                    assert_eq!(p, U256::from_u128(v));
                }
                if b != 0 {
                    let (q, r) = p.div_rem(U256::from_u128(b));
                    assert_eq!(q, U256::from_u128(a), "{a} * {b} / {b}");
                    assert!(r.is_zero());
                }
            }
        }
        // (2^128 - 1)^2 = 2^256 - 2^129 + 1
        let m = U256::mul_u128(u128::MAX, u128::MAX);
        assert_eq!(
            m,
            U256 {
                hi: u128::MAX - 1,
                lo: 1
            }
        );
        assert_eq!(U256::pow10(77).map(|p| p.bits()), Some(256));
        assert_eq!(U256::pow10(78), None);
    }
}
