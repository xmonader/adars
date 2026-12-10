//! Range-constrained integers: Ada's `type T is range A .. B`.
//!
//! The design copies Ada's rule: **arithmetic happens in the base type, and the
//! range is checked when a value goes back into the constrained type.**
//! `a + b` on two `RangedI32`s is a plain `i32`; turning it back into a ranged
//! value (`new`, `try_from`, `checked_add`) is where the check happens.

use core::cmp::Ordering;
use core::fmt;
use core::str::FromStr;

use crate::Discrete;
use crate::distinct::{ClosedAdd, ClosedMul, ClosedNeg};

/// A failed range check in an operator: Ada's `Constraint_Error`.
#[track_caller]
fn constraint<T>(r: Result<T, RangeError>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("range check failed: {e}"),
    }
}

/// A value fell outside a constrained range: Ada's `Constraint_Error`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RangeError {
    /// The offending value. Computed in `i128`, so arithmetic that overflowed
    /// the base type is still reported exactly, except a 64-bit product
    /// beyond the `i128` range, which saturates at `i128::MAX` / `i128::MIN`.
    pub value: i128,
    /// Lower bound of the range.
    pub min: i128,
    /// Upper bound of the range.
    pub max: i128,
}

impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "value {} not in range {} ..= {}",
            self.value, self.min, self.max
        )
    }
}

impl core::error::Error for RangeError {}

/// Error from parsing a ranged integer: Ada's `T'Value`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParseRangedError {
    /// The text is not an integer of the base type.
    Int(core::num::ParseIntError),
    /// The integer is outside the range.
    Range(RangeError),
}

impl fmt::Display for ParseRangedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(e) => e.fmt(f),
            Self::Range(e) => e.fmt(f),
        }
    }
}

impl core::error::Error for ParseRangedError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Int(e) => Some(e),
            Self::Range(e) => Some(e),
        }
    }
}

macro_rules! ranged_ops {
    ($name:ident, $t:ty, $($trait:ident $method:ident $op:tt),*) => {$(
        /// Base-type arithmetic, as in Ada: the result is the plain base
        /// type, and nothing is checked until it is converted back.
        impl<const MIN: $t, const MAX: $t, const A: $t, const B: $t>
            core::ops::$trait<$name<A, B>> for $name<MIN, MAX>
        {
            type Output = $t;
            #[inline]
            fn $method(self, rhs: $name<A, B>) -> $t {
                self.0 $op rhs.0
            }
        }

        impl<const MIN: $t, const MAX: $t> core::ops::$trait<$t> for $name<MIN, MAX> {
            type Output = $t;
            #[inline]
            fn $method(self, rhs: $t) -> $t {
                self.0 $op rhs
            }
        }

        impl<const MIN: $t, const MAX: $t> core::ops::$trait<$name<MIN, MAX>> for $t {
            type Output = $t;
            #[inline]
            fn $method(self, rhs: $name<MIN, MAX>) -> $t {
                self $op rhs.0
            }
        }
    )*};
}

macro_rules! ranged_type {
    ($(#[$doc:meta])* $name:ident, $t:ty) => {
        $(#[$doc])*
        ///
        /// See the [module docs](crate::ranged) for the arithmetic rules.
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(transparent)]
        pub struct $name<const MIN: $t, const MAX: $t>($t);

        impl<const MIN: $t, const MAX: $t> $name<MIN, MAX> {
            const VALID: () = assert!(MIN <= MAX, "empty range: MIN must be <= MAX");

            /// The smallest value: Ada's `T'First`.
            pub const FIRST: Self = {
                let () = Self::VALID;
                Self(MIN)
            };

            /// The largest value: Ada's `T'Last`.
            pub const LAST: Self = {
                let () = Self::VALID;
                Self(MAX)
            };

            /// Check `value` against the range.
            ///
            /// # Errors
            ///
            /// A [`RangeError`] if `value` is outside `MIN ..= MAX`.
            pub const fn new(value: $t) -> Result<Self, RangeError> {
                let () = Self::VALID;
                if value >= MIN && value <= MAX {
                    Ok(Self(value))
                } else {
                    Err(RangeError { value: value as i128, min: MIN as i128, max: MAX as i128 })
                }
            }

            /// A literal checked **at compile time**.
            ///
            /// ```compile_fail
            #[doc = concat!("let x = adars::", stringify!($name), "::<0, 100>::lit::<101>();")]
            /// ```
            pub const fn lit<const V: $t>() -> Self {
                const { assert!(V >= MIN && V <= MAX, "literal out of range") };
                Self(V)
            }

            /// `value` limited to the range.
            pub const fn clamp(value: $t) -> Self {
                let () = Self::VALID;
                if value < MIN {
                    Self(MIN)
                } else if value > MAX {
                    Self(MAX)
                } else {
                    Self(value)
                }
            }

            /// Whether `value` is in range: Ada's `X in T`.
            pub const fn contains(value: $t) -> bool {
                value >= MIN && value <= MAX
            }

            /// The value as the base type.
            pub const fn get(self) -> $t {
                self.0
            }

            /// Convert to a range that contains this one. Infallible, and
            /// checked at compile time.
            ///
            /// ```compile_fail
            #[doc = concat!("let x = adars::", stringify!($name), "::<0, 100>::lit::<5>();")]
            #[doc = concat!("let y: adars::", stringify!($name), "<0, 10> = x.widen();")]
            /// ```
            pub const fn widen<const A: $t, const B: $t>(self) -> $name<A, B> {
                const { assert!(A <= MIN && MAX <= B, "widen: target range must contain the source range") };
                $name(self.0)
            }

            /// Convert to any other range, checking the value: Ada's subtype
            /// conversion.
            ///
            /// # Errors
            ///
            /// A [`RangeError`] if the value is outside the target range.
            pub const fn convert<const A: $t, const B: $t>(self) -> Result<$name<A, B>, RangeError> {
                $name::<A, B>::new(self.0)
            }

            fn from_wide(wide: i128) -> Result<Self, RangeError> {
                let () = Self::VALID;
                if wide >= MIN as i128 && wide <= MAX as i128 {
                    Ok(Self(wide as $t))
                } else {
                    Err(RangeError { value: wide, min: MIN as i128, max: MAX as i128 })
                }
            }

            /// `self + rhs` as a value of this range. Computed in `i128`, so it
            /// never overflows the base type.
            ///
            /// # Errors
            ///
            /// A [`RangeError`] if the sum is outside the range.
            pub fn checked_add(self, rhs: $t) -> Result<Self, RangeError> {
                Self::from_wide(self.0 as i128 + rhs as i128)
            }

            /// `self - rhs` as a value of this range. Computed in `i128`, so it
            /// never overflows the base type.
            ///
            /// # Errors
            ///
            /// A [`RangeError`] if the difference is outside the range.
            pub fn checked_sub(self, rhs: $t) -> Result<Self, RangeError> {
                Self::from_wide(self.0 as i128 - rhs as i128)
            }

            /// `self * rhs` as a value of this range. Computed in `i128`, so it
            /// never overflows the base type.
            ///
            /// # Errors
            ///
            /// A [`RangeError`] if the product is outside the range.
            pub fn checked_mul(self, rhs: $t) -> Result<Self, RangeError> {
                Self::from_wide((self.0 as i128).saturating_mul(rhs as i128))
            }

            /// `self / rhs` as a value of this range, truncated toward zero
            /// like integer division. Computed in `i128`.
            ///
            /// # Errors
            ///
            /// A [`RangeError`] if the quotient is outside the range.
            ///
            /// # Panics
            ///
            /// If `rhs` is zero, like integer division.
            pub fn checked_div(self, rhs: $t) -> Result<Self, RangeError> {
                assert!(rhs != 0, "attempt to divide by zero");
                Self::from_wide(self.0 as i128 / rhs as i128)
            }

            /// `self % rhs` as a value of this range, with the sign of `self`
            /// like integer remainder. Computed in `i128`.
            ///
            /// # Errors
            ///
            /// A [`RangeError`] if the remainder is outside the range.
            ///
            /// # Panics
            ///
            /// If `rhs` is zero, like integer remainder.
            pub fn checked_rem(self, rhs: $t) -> Result<Self, RangeError> {
                assert!(rhs != 0, "attempt to calculate the remainder with a divisor of zero");
                Self::from_wide(self.0 as i128 % rhs as i128)
            }

            /// `-self` as a value of this range. Computed in `i128`.
            ///
            /// # Errors
            ///
            /// A [`RangeError`] if the negation is outside the range.
            pub fn checked_neg(self) -> Result<Self, RangeError> {
                Self::from_wide(-(self.0 as i128))
            }
        }

        /// Sums in the base type, as Ada's arithmetic does: the total may lie
        /// outside the range. Overflow of the base type behaves as for a sum
        /// of plain integers.
        impl<const MIN: $t, const MAX: $t> core::iter::Sum<$name<MIN, MAX>> for $t {
            fn sum<I: Iterator<Item = $name<MIN, MAX>>>(iter: I) -> $t {
                iter.map(|v| v.0).sum()
            }
        }

        impl<'a, const MIN: $t, const MAX: $t> core::iter::Sum<&'a $name<MIN, MAX>> for $t {
            fn sum<I: Iterator<Item = &'a $name<MIN, MAX>>>(iter: I) -> $t {
                iter.map(|v| v.0).sum()
            }
        }

        ranged_ops!($name, $t, Add add +, Sub sub -, Mul mul *, Div div /, Rem rem %);

        /// Ada semantics for distinct types: compute in the base type, then
        /// check the range, panicking on failure (`Constraint_Error`).
        impl<const MIN: $t, const MAX: $t> ClosedAdd for $name<MIN, MAX> {
            #[track_caller]
            fn closed_add(self, rhs: Self) -> Self {
                constraint(Self::from_wide(self.0 as i128 + rhs.0 as i128))
            }
            #[track_caller]
            fn closed_sub(self, rhs: Self) -> Self {
                constraint(Self::from_wide(self.0 as i128 - rhs.0 as i128))
            }
        }

        impl<const MIN: $t, const MAX: $t> ClosedMul for $name<MIN, MAX> {
            #[track_caller]
            fn closed_mul(self, rhs: Self) -> Self {
                constraint(Self::from_wide((self.0 as i128).saturating_mul(rhs.0 as i128)))
            }
        }

        impl<const MIN: $t, const MAX: $t> ClosedNeg for $name<MIN, MAX> {
            #[track_caller]
            fn closed_neg(self) -> Self {
                constraint(Self::from_wide(-(self.0 as i128)))
            }
        }

        /// Comparison with the base type, with the ranged value on the left
        /// (`r == 5`). There is deliberately no `5 == r`: an impl of
        /// `PartialEq<RangedI32<..>> for i32` would make every `i32 == x`
        /// whose right side is inferred (`n == iter.sum()`) ambiguous, in
        /// every crate that depends on adars. Write `5 == r.get()`.
        impl<const MIN: $t, const MAX: $t> PartialEq<$t> for $name<MIN, MAX> {
            fn eq(&self, other: &$t) -> bool {
                self.0 == *other
            }
        }

        impl<const MIN: $t, const MAX: $t> PartialOrd<$t> for $name<MIN, MAX> {
            fn partial_cmp(&self, other: &$t) -> Option<Ordering> {
                self.0.partial_cmp(other)
            }
        }

        impl<const MIN: $t, const MAX: $t> fmt::Debug for $name<MIN, MAX> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}<{}, {}>({})", stringify!($name), MIN, MAX, self.0)
            }
        }

        /// Formats the value as its base type (Ada's `'Image`).
        impl<const MIN: $t, const MAX: $t> fmt::Display for $name<MIN, MAX> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        /// Parses the base type, then checks the range (Ada's `'Value`).
        impl<const MIN: $t, const MAX: $t> FromStr for $name<MIN, MAX> {
            type Err = ParseRangedError;
            /// Text that is an integer but outside the range, even outside
            /// the base type (`"300"` for a `RangedU8`), is a `Range` error
            /// carrying the value; other text is an `Int` error.
            fn from_str(s: &str) -> Result<Self, ParseRangedError> {
                let v: i128 = s.parse().map_err(ParseRangedError::Int)?;
                Self::from_wide(v).map_err(ParseRangedError::Range)
            }
        }

        impl<const MIN: $t, const MAX: $t> From<$name<MIN, MAX>> for $t {
            fn from(v: $name<MIN, MAX>) -> $t {
                v.0
            }
        }

        impl<const MIN: $t, const MAX: $t> TryFrom<$t> for $name<MIN, MAX> {
            type Error = RangeError;
            fn try_from(v: $t) -> Result<Self, RangeError> {
                Self::new(v)
            }
        }

        impl<const MIN: $t, const MAX: $t> Discrete for $name<MIN, MAX> {
            const COUNT: usize = {
                assert!(MIN <= MAX, "empty range: MIN must be <= MAX");
                let n = MAX as i128 - MIN as i128 + 1;
                assert!(n <= usize::MAX as i128, "range too large to be Discrete");
                n as usize
            };
            #[inline]
            fn index(self) -> usize {
                (self.0 as i128 - MIN as i128) as usize
            }
            #[inline]
            fn from_index(index: usize) -> Option<Self> {
                (index < Self::COUNT).then(|| Self((MIN as i128 + index as i128) as $t))
            }
        }
    };
}

ranged_type!(
    /// An `i8` in `MIN ..= MAX`.
    RangedI8,
    i8
);
ranged_type!(
    /// An `i16` in `MIN ..= MAX`.
    RangedI16,
    i16
);
ranged_type!(
    /// An `i32` in `MIN ..= MAX`: Ada's `type T is range MIN .. MAX`.
    RangedI32,
    i32
);
ranged_type!(
    /// An `i64` in `MIN ..= MAX`.
    RangedI64,
    i64
);
ranged_type!(
    /// An `isize` in `MIN ..= MAX`.
    RangedIsize,
    isize
);
ranged_type!(
    /// A `u8` in `MIN ..= MAX`.
    RangedU8,
    u8
);
ranged_type!(
    /// A `u16` in `MIN ..= MAX`.
    RangedU16,
    u16
);
ranged_type!(
    /// A `u32` in `MIN ..= MAX`.
    RangedU32,
    u32
);
ranged_type!(
    /// A `u64` in `MIN ..= MAX`.
    RangedU64,
    u64
);
ranged_type!(
    /// A `usize` in `MIN ..= MAX`: the natural type for an index
    /// (Ada's `Positive range 1 .. N`).
    RangedUsize,
    usize
);
