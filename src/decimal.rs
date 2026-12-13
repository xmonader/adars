//! Decimal fixed point: Ada's `type Money is delta 0.01 digits 12`.
//!
//! `Decimal<DIGITS, SCALE>` holds values with exactly `SCALE` digits after
//! the point and at most `DIGITS` digits in total, stored as a scaled `i64`.
//! Arithmetic is exact. No binary floating point is involved, so `0.1 + 0.2`
//! is `0.3`. As in Ada:
//!
//! - Adding, subtracting and scaling by an integer stay in the type. Going
//!   past `DIGITS` digits is an error (`checked_*`) or a panic (operators):
//!   Ada's `Constraint_Error`.
//! - Multiplying or dividing two decimals gives a value of a type you
//!   choose, **truncated** toward zero (Ada's default) or **rounded** half
//!   away from zero (Ada's `T'Round`) when you ask for it.
//! - Converting between decimal types truncates. [`Decimal::round`] rounds.

use core::fmt;
use core::iter::Sum;
use core::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};
use core::str::FromStr;

mod wide;
pub use wide::WideDecimal;

/// Errors from decimal arithmetic and parsing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DecimalError {
    /// The result needs more digits than the type has.
    Overflow,
    /// Division by zero.
    DivisionByZero,
    /// The text is not a decimal number.
    Syntax,
    /// The text has more fractional digits than the type keeps. Never
    /// rounded silently.
    TooPrecise,
}

impl fmt::Display for DecimalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Overflow => "decimal overflow: result exceeds the type's digits",
            Self::DivisionByZero => "decimal division by zero",
            Self::Syntax => "invalid decimal literal",
            Self::TooPrecise => "decimal literal has more fractional digits than the type",
        })
    }
}

impl core::error::Error for DecimalError {}

const fn pow10(n: u32) -> i128 {
    let mut r = 1i128;
    let mut i = 0;
    while i < n {
        r *= 10;
        i += 1;
    }
    r
}

/// `n / d` rounded half away from zero (`round`) or truncated toward zero.
const fn divide(n: i128, d: i128, round: bool) -> i128 {
    let q = n / d;
    let r = n % d;
    if round && r != 0 && 2 * r.unsigned_abs() >= d.unsigned_abs() {
        if (n < 0) == (d < 0) { q + 1 } else { q - 1 }
    } else {
        q
    }
}

/// Move a raw value from `from` fractional digits to `to` fractional digits.
const fn rescale(raw: i128, from: u32, to: u32, round: bool) -> Option<i128> {
    if to >= from {
        raw.checked_mul(pow10(to - from))
    } else {
        Some(divide(raw, pow10(from - to), round))
    }
}

const fn pow10_u(n: u32) -> u128 {
    let mut r = 1u128;
    let mut i = 0;
    while i < n {
        r *= 10;
        i += 1;
    }
    r
}

/// Parse decimal text at `scale` fractional digits into its sign and
/// `|raw|`, which must be below `limit`. Shared by both decimal types; see
/// [`Decimal::parse`] for the syntax.
pub(crate) const fn parse_raw(
    s: &str,
    scale: u32,
    limit: u128,
) -> Result<(bool, u128), DecimalError> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut neg = false;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut raw: u128 = 0;
    let mut digits = 0u32;
    let mut frac: Option<u32> = None;
    let mut prev_digit = false;
    while i < b.len() {
        let c = b[i];
        match c {
            b'0'..=b'9' => {
                if let Some(f) = frac {
                    frac = Some(f + 1);
                    // Digits past `scale` must be zeros: `1.500` is
                    // exactly `1.50`; `1.505` is not representable.
                    if f >= scale {
                        if c != b'0' {
                            return Err(DecimalError::TooPrecise);
                        }
                        digits += 1;
                        prev_digit = true;
                        i += 1;
                        continue;
                    }
                }
                raw = match raw.checked_mul(10) {
                    Some(r) if r + ((c - b'0') as u128) < limit => r + (c - b'0') as u128,
                    _ => return Err(DecimalError::Overflow),
                };
                digits += 1;
                prev_digit = true;
            }
            // `_` only between two digits, as in Ada.
            b'_' if prev_digit && i + 1 < b.len() && b[i + 1].is_ascii_digit() => {
                prev_digit = false
            }
            b'.' if frac.is_none() && prev_digit => {
                frac = Some(0);
                prev_digit = false;
            }
            _ => return Err(DecimalError::Syntax),
        }
        i += 1;
    }
    if digits == 0 || !prev_digit {
        return Err(DecimalError::Syntax);
    }
    let have = match frac {
        Some(f) if f > scale => scale,
        Some(f) => f,
        None => 0,
    };
    match raw.checked_mul(pow10_u(scale - have)) {
        Some(r) if r < limit => Ok((neg, r)),
        _ => Err(DecimalError::Overflow),
    }
}

/// Write `±abs × 10^-scale` with exactly `scale` fractional digits.
pub(crate) fn fmt_raw(
    f: &mut fmt::Formatter<'_>,
    nonneg: bool,
    abs: u128,
    scale: u32,
) -> fmt::Result {
    let unit = pow10_u(scale);
    // Build into a stack buffer so width, `+` and zero-padding flags
    // apply to the whole number; the sign goes through `pad_integral`.
    let mut buf = [0u8; 48];
    let mut w = Writer {
        buf: &mut buf,
        len: 0,
    };
    let r = if scale == 0 {
        fmt::write(&mut w, format_args!("{abs}"))
    } else {
        fmt::write(
            &mut w,
            format_args!(
                "{}.{:0width$}",
                abs / unit,
                abs % unit,
                width = scale as usize
            ),
        )
    };
    r.map_err(|_| fmt::Error)?;
    let len = w.len;
    f.pad_integral(
        nonneg,
        "",
        core::str::from_utf8(&buf[..len]).map_err(|_| fmt::Error)?,
    )
}

/// A decimal fixed-point number: `DIGITS` significant digits, `SCALE` of
/// them after the point. `DIGITS <= 18`, `SCALE <= DIGITS`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Decimal<const DIGITS: u32, const SCALE: u32>(i64);

/// Zero. Invalid parameters fail to compile here too, as in every constant:
///
/// ```compile_fail
/// let _ = adars::Decimal::<25, 2>::default();
/// ```
///
/// ```compile_fail
/// let _ = adars::Decimal::<3, 7>::DELTA;
/// ```
impl<const DIGITS: u32, const SCALE: u32> Default for Decimal<DIGITS, SCALE> {
    fn default() -> Self {
        Self::ZERO
    }
}

impl<const DIGITS: u32, const SCALE: u32> Decimal<DIGITS, SCALE> {
    const VALID: () = assert!(
        DIGITS >= 1 && DIGITS <= 18 && SCALE <= DIGITS,
        "Decimal needs 1 <= DIGITS <= 18 and SCALE <= DIGITS"
    );
    /// Exclusive bound on `|raw|`.
    const LIMIT: i128 = {
        let () = Self::VALID;
        pow10(DIGITS)
    };

    /// Zero.
    pub const ZERO: Self = {
        let () = Self::VALID;
        Self(0)
    };
    /// The step between neighbouring values, `10^-SCALE`: Ada's `T'Delta`
    /// (and `T'Small`).
    pub const DELTA: Self = {
        let () = Self::VALID;
        Self(1)
    };
    /// The largest value, all nines: Ada's `T'Last`.
    pub const MAX: Self = Self((Self::LIMIT - 1) as i64);
    /// The smallest value: Ada's `T'First`.
    pub const MIN: Self = Self(-(Self::LIMIT - 1) as i64);

    const fn from_wide(raw: i128) -> Result<Self, DecimalError> {
        if raw > -Self::LIMIT && raw < Self::LIMIT {
            Ok(Self(raw as i64))
        } else {
            Err(DecimalError::Overflow)
        }
    }

    /// The value `raw × 10^-SCALE`.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if `raw` has more than `DIGITS` digits.
    pub const fn from_raw(raw: i64) -> Result<Self, DecimalError> {
        Self::from_wide(raw as i128)
    }

    /// The scaled integer: the value times `10^SCALE`.
    #[must_use]
    pub const fn raw(self) -> i64 {
        self.0
    }

    /// The integer `n` as a decimal.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if `n`, scaled, has more than `DIGITS` digits.
    pub const fn from_int(n: i64) -> Result<Self, DecimalError> {
        Self::from_wide(n as i128 * pow10(SCALE))
    }

    /// The integer part, truncated toward zero.
    #[must_use]
    pub const fn trunc(self) -> i64 {
        (self.0 as i128 / pow10(SCALE)) as i64
    }

    /// Parse exactly, Ada literal style: an optional sign, digits with
    /// optional `_` separators, and an optional point. A value that needs
    /// more fractional digits than `SCALE` is an error, never rounded;
    /// trailing zeros past `SCALE` are fine (`"1.500"` is `1.50`).
    ///
    /// # Errors
    ///
    /// `TooPrecise` for a nonzero fractional digit past `SCALE`, `Overflow` for more than `DIGITS` digits, and `Syntax` for text that is not a decimal literal.
    pub const fn parse(s: &str) -> Result<Self, DecimalError> {
        let () = Self::VALID;
        match parse_raw(s, SCALE, Self::LIMIT as u128) {
            Ok((neg, abs)) => {
                let raw = abs as i128;
                Self::from_wide(if neg { -raw } else { raw })
            }
            Err(e) => Err(e),
        }
    }

    /// A literal. In a `const` an invalid literal is a **compile error**;
    /// elsewhere it panics.
    ///
    /// ```
    /// type Money = adars::Decimal<12, 2>;
    /// const FEE: Money = Money::lit("2.50");
    /// assert_eq!(FEE.to_string(), "2.50");
    /// ```
    /// ```compile_fail
    /// type Money = adars::Decimal<12, 2>;
    /// const FEE: Money = Money::lit("2.505"); // too precise
    /// ```
    ///
    /// # Panics
    ///
    /// At compile time in a `const` context, otherwise at run time, if `s` does not parse (see [`parse`](Self::parse)).
    #[must_use]
    pub const fn lit(s: &str) -> Self {
        let () = Self::VALID;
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
        Self::from_wide(self.0 as i128 + rhs.0 as i128)
    }

    /// `self - rhs`, or `Overflow`.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the result has more than `DIGITS` digits.
    pub const fn checked_sub(self, rhs: Self) -> Result<Self, DecimalError> {
        Self::from_wide(self.0 as i128 - rhs.0 as i128)
    }

    /// `self × n` for an integer `n`. Exact, or `Overflow`.
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the result has more than `DIGITS` digits.
    pub const fn checked_mul_int(self, n: i64) -> Result<Self, DecimalError> {
        Self::from_wide(self.0 as i128 * n as i128)
    }

    /// `self / n` for an integer `n`, truncated toward zero.
    ///
    /// # Errors
    ///
    /// `DecimalError::DivisionByZero` if `n` is zero. The quotient itself always fits.
    pub const fn checked_div_int(self, n: i64) -> Result<Self, DecimalError> {
        if n == 0 {
            return Err(DecimalError::DivisionByZero);
        }
        Self::from_wide(divide(self.0 as i128, n as i128, false))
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

    /// The product as a decimal of your chosen type, truncated toward zero
    /// (Ada's default for decimal multiplication).
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the product does not fit the result type.
    pub const fn mul<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        self,
        rhs: Decimal<D2, S2>,
    ) -> Result<Decimal<D3, S3>, DecimalError> {
        Self::mul_impl(self, rhs, false)
    }

    /// The product, rounded half away from zero (Ada's `T'Round`).
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the product does not fit the result type.
    pub const fn mul_round<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        self,
        rhs: Decimal<D2, S2>,
    ) -> Result<Decimal<D3, S3>, DecimalError> {
        Self::mul_impl(self, rhs, true)
    }

    const fn mul_impl<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        a: Self,
        b: Decimal<D2, S2>,
        round: bool,
    ) -> Result<Decimal<D3, S3>, DecimalError> {
        let product = a.0 as i128 * b.0 as i128; // < 10^36, fits
        match rescale(product, SCALE + S2, S3, round) {
            Some(raw) => Decimal::<D3, S3>::from_wide(raw),
            None => Err(DecimalError::Overflow),
        }
    }

    /// The quotient as a decimal of your chosen type, truncated toward zero.
    ///
    /// # Errors
    ///
    /// `DecimalError::DivisionByZero` if `rhs` is zero, `Overflow` if the quotient does not fit the result type.
    pub const fn div<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        self,
        rhs: Decimal<D2, S2>,
    ) -> Result<Decimal<D3, S3>, DecimalError> {
        Self::div_impl(self, rhs, false)
    }

    /// The quotient, rounded half away from zero.
    ///
    /// # Errors
    ///
    /// `DecimalError::DivisionByZero` if `rhs` is zero, `Overflow` if the quotient does not fit the result type.
    pub const fn div_round<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        self,
        rhs: Decimal<D2, S2>,
    ) -> Result<Decimal<D3, S3>, DecimalError> {
        Self::div_impl(self, rhs, true)
    }

    const fn div_impl<const D2: u32, const S2: u32, const D3: u32, const S3: u32>(
        a: Self,
        b: Decimal<D2, S2>,
        round: bool,
    ) -> Result<Decimal<D3, S3>, DecimalError> {
        if b.0 == 0 {
            return Err(DecimalError::DivisionByZero);
        }
        // result_raw = a.raw × 10^(S2 + S3 − SCALE) / b.raw
        let (num, den) = if S2 + S3 >= SCALE {
            match (a.0 as i128).checked_mul(pow10(S2 + S3 - SCALE)) {
                Some(n) => (n, b.0 as i128),
                None => return Err(DecimalError::Overflow),
            }
        } else {
            (a.0 as i128, b.0 as i128 * pow10(SCALE - S2 - S3))
        };
        Decimal::<D3, S3>::from_wide(divide(num, den, round))
    }

    /// Convert to another decimal type, truncating extra fractional digits
    /// (Ada's conversion).
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the value does not fit the target type.
    pub const fn convert<const D2: u32, const S2: u32>(
        self,
    ) -> Result<Decimal<D2, S2>, DecimalError> {
        match rescale(self.0 as i128, SCALE, S2, false) {
            Some(raw) => Decimal::<D2, S2>::from_wide(raw),
            None => Err(DecimalError::Overflow),
        }
    }

    /// Convert to another decimal type, rounding half away from zero (Ada's
    /// `T'Round`).
    ///
    /// # Errors
    ///
    /// `DecimalError::Overflow` if the rounded value does not fit the target type.
    pub const fn round<const D2: u32, const S2: u32>(
        self,
    ) -> Result<Decimal<D2, S2>, DecimalError> {
        match rescale(self.0 as i128, SCALE, S2, true) {
            Some(raw) => Decimal::<D2, S2>::from_wide(raw),
            None => Err(DecimalError::Overflow),
        }
    }

    /// The nearest `f64`, for display or statistics. Never feed it back.
    #[must_use]
    pub fn to_f64(self) -> f64 {
        self.0 as f64 / pow10(SCALE) as f64
    }
}

fn overflow<T>(r: Result<T, DecimalError>, op: &str) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("{e} in `{op}`"),
    }
}

/// Panics on overflow, like Ada's `Constraint_Error`. Use `checked_add` to
/// handle it.
impl<const D: u32, const S: u32> Add for Decimal<D, S> {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        overflow(self.checked_add(rhs), "+")
    }
}

/// Panics on overflow. Use `checked_sub` to handle it.
impl<const D: u32, const S: u32> Sub for Decimal<D, S> {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        overflow(self.checked_sub(rhs), "-")
    }
}

impl<const D: u32, const S: u32> AddAssign for Decimal<D, S> {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl<const D: u32, const S: u32> SubAssign for Decimal<D, S> {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl<const D: u32, const S: u32> Neg for Decimal<D, S> {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

/// Exact scaling by an integer. Panics on overflow.
impl<const D: u32, const S: u32> Mul<i64> for Decimal<D, S> {
    type Output = Self;
    fn mul(self, n: i64) -> Self {
        overflow(self.checked_mul_int(n), "*")
    }
}

/// Division by an integer, truncated toward zero. Panics on zero.
impl<const D: u32, const S: u32> Div<i64> for Decimal<D, S> {
    type Output = Self;
    fn div(self, n: i64) -> Self {
        overflow(self.checked_div_int(n), "/")
    }
}

impl<const D: u32, const S: u32> crate::ClosedAdd for Decimal<D, S> {
    fn closed_add(self, rhs: Self) -> Self {
        self + rhs
    }
    fn closed_sub(self, rhs: Self) -> Self {
        self - rhs
    }
}

impl<const D: u32, const S: u32> crate::ClosedNeg for Decimal<D, S> {
    fn closed_neg(self) -> Self {
        -self
    }
}

impl<const D: u32, const S: u32> Sum for Decimal<D, S> {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self::ZERO, |a, b| a + b)
    }
}

impl<'a, const D: u32, const S: u32> Sum<&'a Self> for Decimal<D, S> {
    fn sum<I: Iterator<Item = &'a Self>>(iter: I) -> Self {
        iter.fold(Self::ZERO, |a, b| a + *b)
    }
}

/// Always shows exactly `SCALE` fractional digits: `12.30`, `-0.05`.
impl<const D: u32, const S: u32> fmt::Display for Decimal<D, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_raw(f, self.0 >= 0, self.0.unsigned_abs() as u128, S)
    }
}

pub(crate) struct Writer<'a> {
    pub(crate) buf: &'a mut [u8],
    pub(crate) len: usize,
}

impl fmt::Write for Writer<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len + s.len();
        self.buf
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

impl<const D: u32, const S: u32> fmt::Debug for Decimal<D, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Decimal<{D}, {S}>({self})")
    }
}

impl<const D: u32, const S: u32> FromStr for Decimal<D, S> {
    type Err = DecimalError;
    fn from_str(s: &str) -> Result<Self, DecimalError> {
        Self::parse(s)
    }
}
