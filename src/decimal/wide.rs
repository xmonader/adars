//! `WideDecimal`: the same decimal fixed point as [`Decimal`], up to 38
//! digits, stored as an `i128`.

use core::fmt;
use core::iter::Sum;
use core::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};
use core::str::FromStr;

use super::{Decimal, DecimalError, fmt_raw, parse_raw, pow10_u};
use crate::u256::U256;

/// A decimal fixed-point number of up to 38 digits: [`Decimal`] with an
/// `i128` inside. `DIGITS <= 38`, `SCALE <= DIGITS`.
///
/// It has the same operations and the same rules as [`Decimal`]: exact
/// addition and integer scaling, a result type you choose for products and
/// quotients, truncation unless you ask for rounding, and errors or panics
/// instead of silent rounding. Products and quotients are computed in 256
/// bits, so no intermediate result overflows. Use it for amounts counted in
/// a tiny unit, such as a cryptocurrency with 18 or 24 decimals:
///
/// ```
/// use adars::WideDecimal;
///
/// /// NEAR: 24 decimals ("yocto"), total supply around 10^9.
/// type Near = WideDecimal<36, 24>;
///
/// let amount: Near = "1.5".parse().unwrap();
/// assert_eq!(amount.raw(), 1_500_000_000_000_000_000_000_000); // exact yocto
/// let fee = Near::lit("0.000000000000000000000001");
/// assert_eq!((amount - fee).to_string(), "1.499999999999999999999999");
///
/// // A product picks its own type; 256-bit intermediates cannot overflow.
/// let rate = WideDecimal::<6, 4>::lit("1.0500");
/// let grown: Near = amount.mul_round(rate).unwrap();
/// assert_eq!(grown.to_string(), "1.575000000000000000000000");
/// ```
///
/// A [`Decimal`] converts into a `WideDecimal` with the same parameters with
/// `From`, and back with `TryFrom` (which fails with `Overflow` when the
/// value has more than 18 digits).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct WideDecimal<const DIGITS: u32, const SCALE: u32>(i128);

/// Zero. Invalid parameters fail to compile:
///
/// ```compile_fail
/// let _ = adars::WideDecimal::<39, 2>::default();
/// ```
impl<const DIGITS: u32, const SCALE: u32> Default for WideDecimal<DIGITS, SCALE> {
    fn default() -> Self {
        Self::ZERO
    }
}

impl<const DIGITS: u32, const SCALE: u32> WideDecimal<DIGITS, SCALE> {
    const VALID: () = assert!(
        DIGITS >= 1 && DIGITS <= 38 && SCALE <= DIGITS,
        "WideDecimal needs 1 <= DIGITS <= 38 and SCALE <= DIGITS"
    );
    /// Exclusive bound on `|raw|`.
    const LIMIT: u128 = {
        let () = Self::VALID;
        pow10_u(DIGITS)
    };

    /// Zero.
    pub const ZERO: Self = {
        let () = Self::VALID;
        Self(0)
    };
    /// The step between neighbouring values, `10^-SCALE`.
    pub const DELTA: Self = {
        let () = Self::VALID;
        Self(1)
    };
    /// The largest value, all nines.
    pub const MAX: Self = Self((Self::LIMIT - 1) as i128);
    /// The smallest value.
    pub const MIN: Self = Self(-((Self::LIMIT - 1) as i128));

    const fn from_wide(raw: i128) -> Result<Self, DecimalError> {
        if raw.unsigned_abs() < Self::LIMIT {
            Ok(Self(raw))
        } else {
            Err(DecimalError::Overflow)
        }
    }

    /// Build from a sign and a 256-bit magnitude.
    const fn from_mag(neg: bool, mag: U256) -> Result<Self, DecimalError> {
        match mag.to_u128() {
            Some(abs) if abs < Self::LIMIT => {
                let raw = abs as i128;
                Ok(Self(if neg { -raw } else { raw }))
            }
            _ => Err(DecimalError::Overflow),
        }
    }

    /// The value `raw × 10^-SCALE`.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if `raw` has more than `DIGITS` digits.
    pub const fn from_raw(raw: i128) -> Result<Self, DecimalError> {
        Self::from_wide(raw)
    }

    /// The scaled integer: the value times `10^SCALE`.
    #[must_use]
    pub const fn raw(self) -> i128 {
        self.0
    }

    /// The integer `n` as a decimal.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if `n`, scaled, has more than `DIGITS` digits.
    pub const fn from_int(n: i128) -> Result<Self, DecimalError> {
        match n.checked_mul(pow10_u(SCALE) as i128) {
            Some(raw) => Self::from_wide(raw),
            None => Err(DecimalError::Overflow),
        }
    }

    /// The integer part, truncated toward zero.
    #[must_use]
    pub const fn trunc(self) -> i128 {
        self.0 / pow10_u(SCALE) as i128
    }

    /// Parse exactly, with the syntax and errors of [`Decimal::parse`].
    ///
    /// # Errors
    ///
    /// `TooPrecise` for a nonzero fractional digit past `SCALE`, `Overflow` for more than `DIGITS` digits, and `Syntax` for text that is not a decimal literal.
    pub const fn parse(s: &str) -> Result<Self, DecimalError> {
        match parse_raw(s, SCALE, Self::LIMIT) {
            Ok((neg, abs)) => Self::from_mag(neg, U256::from_u128(abs)),
            Err(e) => Err(e),
        }
    }

    /// A literal. In a `const` an invalid literal is a **compile error**;
    /// elsewhere it panics.
    ///
    /// ```compile_fail
    /// type Wei = adars::WideDecimal<38, 18>;
    /// const ONE: Wei = Wei::lit("0.0000000000000000001"); // 19 decimals
    /// ```
    ///
    /// # Panics
    ///
    /// At compile time in a `const` context, otherwise at run time, if `s` does not parse (see [`parse`](Self::parse)).
    #[must_use]
    pub const fn lit(s: &str) -> Self {
        match Self::parse(s) {
            Ok(v) => v,
            Err(DecimalError::TooPrecise) => {
                panic!("decimal literal has more fractional digits than the type")
            }
            Err(DecimalError::Overflow) => panic!("decimal literal exceeds the type's digits"),
            Err(_) => panic!("invalid decimal literal"),
        }
    }

    /// `self + rhs`, or `Overflow`.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the result has more than `DIGITS` digits.
    pub const fn checked_add(self, rhs: Self) -> Result<Self, DecimalError> {
        // With 38 digits the sum can pass `i128::MAX`.
        match self.0.checked_add(rhs.0) {
            Some(raw) => Self::from_wide(raw),
            None => Err(DecimalError::Overflow),
        }
    }

    /// `self - rhs`, or `Overflow`.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the result has more than `DIGITS` digits.
    pub const fn checked_sub(self, rhs: Self) -> Result<Self, DecimalError> {
        match self.0.checked_sub(rhs.0) {
            Some(raw) => Self::from_wide(raw),
            None => Err(DecimalError::Overflow),
        }
    }

    /// `self × n` for an integer `n`. Exact, or `Overflow`.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the result has more than `DIGITS` digits.
    pub const fn checked_mul_int(self, n: i128) -> Result<Self, DecimalError> {
        match self.0.checked_mul(n) {
            Some(raw) => Self::from_wide(raw),
            None => Err(DecimalError::Overflow),
        }
    }

    /// `self / n` for an integer `n`, truncated toward zero.
    ///
    /// # Errors
    ///
    /// `DecimalError::DivisionByZero` if `n` is zero. The quotient itself always fits.
    pub const fn checked_div_int(self, n: i128) -> Result<Self, DecimalError> {
        if n == 0 {
            return Err(DecimalError::DivisionByZero);
        }
        // `|self| < 10^38`, so `i128::MIN / -1` cannot happen.
        Self::from_wide(self.0 / n)
    }

    /// The absolute value.
    #[must_use]
    pub const fn abs(self) -> Self {
        Self(self.0.abs())
    }

    /// Whether the value is negative.
    #[must_use]
    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    /// The product as a decimal of your chosen type, truncated toward zero.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the product does not fit the result type.
    pub const fn mul<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        self,
        rhs: WideDecimal<D2, S2>,
    ) -> Result<WideDecimal<D3, S3>, DecimalError> {
        Self::mul_impl(self, rhs, false)
    }

    /// The product, rounded half away from zero (Ada's `T'Round`).
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the product does not fit the result type.
    pub const fn mul_round<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        self,
        rhs: WideDecimal<D2, S2>,
    ) -> Result<WideDecimal<D3, S3>, DecimalError> {
        Self::mul_impl(self, rhs, true)
    }

    const fn mul_impl<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        a: Self,
        b: WideDecimal<D2, S2>,
        round: bool,
    ) -> Result<WideDecimal<D3, S3>, DecimalError> {
        let neg = (a.0 < 0) != (b.0 < 0);
        // Below 10^76, so it fits 256 bits.
        let product = U256::mul_u128(a.0.unsigned_abs(), b.0.unsigned_abs());
        let from = SCALE + S2;
        let mag = if S3 >= from {
            match product.checked_mul_pow10(S3 - from) {
                Some(m) => m,
                None => return Err(DecimalError::Overflow),
            }
        } else {
            match U256::pow10(from - S3) {
                // `from - S3 <= 76`, below 2^255.
                Some(d) => product.div(d, round),
                None => U256::ZERO,
            }
        };
        WideDecimal::<D3, S3>::from_mag(neg, mag)
    }

    /// The quotient as a decimal of your chosen type, truncated toward zero.
    ///
    /// # Errors
    ///
    /// `DecimalError::DivisionByZero` if `rhs` is zero, `Overflow` if the quotient does not fit the result type.
    pub const fn div<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        self,
        rhs: WideDecimal<D2, S2>,
    ) -> Result<WideDecimal<D3, S3>, DecimalError> {
        Self::div_impl(self, rhs, false)
    }

    /// The quotient, rounded half away from zero.
    ///
    /// # Errors
    ///
    /// `DecimalError::DivisionByZero` if `rhs` is zero, `Overflow` if the quotient does not fit the result type.
    pub const fn div_round<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        self,
        rhs: WideDecimal<D2, S2>,
    ) -> Result<WideDecimal<D3, S3>, DecimalError> {
        Self::div_impl(self, rhs, true)
    }

    const fn div_impl<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        a: Self,
        b: WideDecimal<D2, S2>,
        round: bool,
    ) -> Result<WideDecimal<D3, S3>, DecimalError> {
        if b.0 == 0 {
            return Err(DecimalError::DivisionByZero);
        }
        let neg = (a.0 < 0) != (b.0 < 0);
        let (am, bm) = (
            U256::from_u128(a.0.unsigned_abs()),
            U256::from_u128(b.0.unsigned_abs()),
        );
        // result_raw = a.raw × 10^(S2 + S3 − SCALE) / b.raw
        let (num, den) = if S2 + S3 >= SCALE {
            match am.checked_mul_pow10(S2 + S3 - SCALE) {
                Some(n) => (n, bm),
                // The numerator passes 2^256 while `b.raw < 10^38`, so the
                // quotient passes 10^38: too big for any result type.
                None => return Err(DecimalError::Overflow),
            }
        } else {
            match bm.checked_mul_pow10(SCALE - S2 - S3) {
                // At most 10^38 × 10^38, below 2^255.
                Some(d) => (am, d),
                None => return Err(DecimalError::Overflow),
            }
        };
        WideDecimal::<D3, S3>::from_mag(neg, num.div(den, round))
    }

    const fn rescale<const D2: u32, const S2: u32>(
        self,
        round: bool,
    ) -> Result<WideDecimal<D2, S2>, DecimalError> {
        let neg = self.0 < 0;
        let mag = U256::from_u128(self.0.unsigned_abs());
        let mag = if S2 >= SCALE {
            match mag.checked_mul_pow10(S2 - SCALE) {
                Some(m) => m,
                None => return Err(DecimalError::Overflow),
            }
        } else {
            mag.div(U256::from_u128(pow10_u(SCALE - S2)), round)
        };
        WideDecimal::<D2, S2>::from_mag(neg, mag)
    }

    /// Convert to another wide decimal type, truncating extra fractional
    /// digits (Ada's conversion).
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the value does not fit the target type.
    pub const fn convert<const D2: u32, const S2: u32>(
        self,
    ) -> Result<WideDecimal<D2, S2>, DecimalError> {
        self.rescale(false)
    }

    /// Convert to another wide decimal type, rounding half away from zero.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the rounded value does not fit the target type.
    pub const fn round<const D2: u32, const S2: u32>(
        self,
    ) -> Result<WideDecimal<D2, S2>, DecimalError> {
        self.rescale(true)
    }

    /// The nearest `f64`, for display or statistics. Never feed it back.
    #[must_use]
    pub fn to_f64(self) -> f64 {
        // Parse the exact digits: correctly rounded, unlike dividing two
        // floats that are each already rounded.
        let mut buf = [0u8; 48];
        let mut w = super::Writer {
            buf: &mut buf,
            len: 0,
        };
        let unit = pow10_u(SCALE);
        let abs = self.0.unsigned_abs();
        let sign = if self.0 < 0 { "-" } else { "" };
        let written = fmt::write(
            &mut w,
            format_args!(
                "{sign}{}.{:0width$}e0",
                abs / unit,
                abs % unit,
                width = SCALE as usize
            ),
        );
        let len = w.len;
        match (written, core::str::from_utf8(&buf[..len])) {
            (Ok(()), Ok(text)) => text.parse().unwrap_or(f64::NAN),
            _ => f64::NAN,
        }
    }
}

impl<const D: u32, const S: u32> From<Decimal<D, S>> for WideDecimal<D, S> {
    fn from(d: Decimal<D, S>) -> Self {
        Self(d.raw() as i128)
    }
}

/// Fails with `Overflow` when the value has more digits than a [`Decimal`]
/// holds.
impl<const D: u32, const S: u32> TryFrom<WideDecimal<D, S>> for Decimal<D, S> {
    type Error = DecimalError;
    fn try_from(w: WideDecimal<D, S>) -> Result<Self, DecimalError> {
        match i64::try_from(w.0) {
            Ok(raw) => Decimal::from_raw(raw),
            Err(_) => Err(DecimalError::Overflow),
        }
    }
}

fn overflow<T>(r: Result<T, DecimalError>, op: &str) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("{e} in `{op}`"),
    }
}

/// Panics on overflow. Use `checked_add` to handle it.
impl<const D: u32, const S: u32> Add for WideDecimal<D, S> {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        overflow(self.checked_add(rhs), "+")
    }
}

/// Panics on overflow. Use `checked_sub` to handle it.
impl<const D: u32, const S: u32> Sub for WideDecimal<D, S> {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        overflow(self.checked_sub(rhs), "-")
    }
}

impl<const D: u32, const S: u32> AddAssign for WideDecimal<D, S> {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl<const D: u32, const S: u32> SubAssign for WideDecimal<D, S> {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl<const D: u32, const S: u32> Neg for WideDecimal<D, S> {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

/// Exact scaling by an integer. Panics on overflow.
impl<const D: u32, const S: u32> Mul<i128> for WideDecimal<D, S> {
    type Output = Self;
    fn mul(self, n: i128) -> Self {
        overflow(self.checked_mul_int(n), "*")
    }
}

/// Division by an integer, truncated toward zero. Panics on zero.
impl<const D: u32, const S: u32> Div<i128> for WideDecimal<D, S> {
    type Output = Self;
    fn div(self, n: i128) -> Self {
        overflow(self.checked_div_int(n), "/")
    }
}

impl<const D: u32, const S: u32> crate::ClosedAdd for WideDecimal<D, S> {
    fn closed_add(self, rhs: Self) -> Self {
        self + rhs
    }
    fn closed_sub(self, rhs: Self) -> Self {
        self - rhs
    }
}

impl<const D: u32, const S: u32> crate::ClosedNeg for WideDecimal<D, S> {
    fn closed_neg(self) -> Self {
        -self
    }
}

impl<const D: u32, const S: u32> Sum for WideDecimal<D, S> {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self::ZERO, |a, b| a + b)
    }
}

impl<'a, const D: u32, const S: u32> Sum<&'a Self> for WideDecimal<D, S> {
    fn sum<I: Iterator<Item = &'a Self>>(iter: I) -> Self {
        iter.fold(Self::ZERO, |a, b| a + *b)
    }
}

/// Always shows exactly `SCALE` fractional digits.
impl<const D: u32, const S: u32> fmt::Display for WideDecimal<D, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_raw(f, self.0 >= 0, self.0.unsigned_abs(), S)
    }
}

impl<const D: u32, const S: u32> fmt::Debug for WideDecimal<D, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WideDecimal<{D}, {S}>({self})")
    }
}

impl<const D: u32, const S: u32> FromStr for WideDecimal<D, S> {
    type Err = DecimalError;
    fn from_str(s: &str) -> Result<Self, DecimalError> {
        Self::parse(s)
    }
}
