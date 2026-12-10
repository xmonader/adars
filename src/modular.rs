//! Modular types with any modulus: Ada's `type Hour is mod 24`.
//!
//! Unlike [ranged](crate::ranged) types, arithmetic stays inside the type and
//! wraps around the modulus, so `ModU8<24>` hours add like a clock. Rust's
//! `Wrapping` covers only power-of-two moduli. The modulus parameter is one
//! size wider than the storage, so `ModU8<256>` uses the whole byte.
//!
//! An out-of-range modulus is a compile error wherever the type is used,
//! literals included:
//!
//! ```compile_fail
//! let h = adars::ModU8::<1000>::lit::<5>(); // 1000 does not fit a byte
//! ```

use core::fmt;
use core::ops::{Add, AddAssign, BitAnd, BitOr, BitXor, Mul, MulAssign, Neg, Not, Sub, SubAssign};
use core::str::FromStr;

use crate::distinct::{ClosedAdd, ClosedMul, ClosedNeg};
use crate::{Discrete, ParseRangedError, RangeError};

macro_rules! modular_type {
    ($(#[$doc:meta])* $name:ident, $t:ty, $m:ty) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(transparent)]
        pub struct $name<const M: $m>($t);

        /// Zero. An invalid modulus fails to compile here too:
        ///
        /// ```compile_fail
        #[doc = concat!("let _ = adars::", stringify!($name), "::<0>::default();")]
        /// ```
        impl<const M: $m> Default for $name<M> {
            fn default() -> Self {
                Self::ZERO
            }
        }

        impl<const M: $m> $name<M> {
            const VALID: () = assert!(
                M >= 1 && M <= <$t>::MAX as $m + 1,
                "modulus must be in 1 ..= 2^bits"
            );

            /// The modulus, Ada's `T'Modulus`, as the wide type.
            pub const MODULUS: $m = {
                let () = Self::VALID;
                M
            };

            /// Zero.
            pub const ZERO: Self = {
                let () = Self::VALID;
                Self(0)
            };

            /// The largest value, `M - 1`.
            pub const LAST: Self = {
                let () = Self::VALID;
                Self((M - 1) as $t)
            };

            /// `value` if it is below the modulus. Like Ada's conversion, this
            /// does not wrap.
            ///
            /// # Errors
            ///
            /// A [`RangeError`] if `value` is not below the modulus.
            pub const fn new(value: $t) -> Result<Self, RangeError> {
                let () = Self::VALID;
                if (value as $m) < M {
                    Ok(Self(value))
                } else {
                    Err(RangeError { value: value as i128, min: 0, max: (M - 1) as i128 })
                }
            }

            /// `value` reduced modulo `M`: Ada's `T'Mod (X)`. Accepts any
            /// integer that fits in `i128`, negatives included.
            pub const fn modulo(value: i128) -> Self {
                let () = Self::VALID;
                Self(value.rem_euclid(M as i128) as $t)
            }

            /// A literal checked at compile time, against the modulus and for a
            /// valid modulus:
            ///
            /// ```compile_fail
            #[doc = concat!("let h = adars::", stringify!($name), "::<24>::lit::<24>();")]
            /// ```

            pub const fn lit<const V: $t>() -> Self {
                let () = Self::VALID;
                const { assert!((V as $m) < M, "literal not below the modulus") };
                Self(V)
            }

            /// The value as the storage type.
            pub const fn get(self) -> $t {
                self.0
            }

            const fn wrap(wide: u128) -> Self {
                Self((wide % M as u128) as $t)
            }

            /// `self` raised to `exp`, modulo `M`.
            #[must_use]
            pub const fn pow(self, mut exp: u32) -> Self {
                let mut base = self.0 as u128;
                let mut acc = 1u128 % M as u128;
                while exp > 0 {
                    if exp & 1 == 1 {
                        acc = acc * base % M as u128;
                    }
                    base = base * base % M as u128;
                    exp >>= 1;
                }
                Self(acc as $t)
            }

            /// The multiplicative inverse, if `self` is coprime with `M`.
            pub const fn inverse(self) -> Option<Self> {
                // Extended Euclid on (a, M).
                let (mut r0, mut r1) = (M as i128, self.0 as i128);
                let (mut t0, mut t1) = (0i128, 1i128);
                while r1 != 0 {
                    let q = r0 / r1;
                    (r0, r1) = (r1, r0 - q * r1);
                    (t0, t1) = (t1, t0 - q * t1);
                }
                if r0 == 1 { Some(Self::modulo(t0)) } else { None }
            }
        }

        impl<const M: $m> Add for $name<M> {
            type Output = Self;
            #[inline]
            fn add(self, rhs: Self) -> Self {
                Self::wrap(self.0 as u128 + rhs.0 as u128)
            }
        }

        impl<const M: $m> Sub for $name<M> {
            type Output = Self;
            #[inline]
            fn sub(self, rhs: Self) -> Self {
                Self::wrap(self.0 as u128 + M as u128 - rhs.0 as u128)
            }
        }

        impl<const M: $m> Mul for $name<M> {
            type Output = Self;
            #[inline]
            fn mul(self, rhs: Self) -> Self {
                Self::wrap(self.0 as u128 * rhs.0 as u128)
            }
        }

        /// A base-type operand is first reduced modulo `M`, like Ada's
        /// `T'Mod`.
        impl<const M: $m> Add<$t> for $name<M> {
            type Output = Self;
            #[inline]
            fn add(self, rhs: $t) -> Self {
                self + Self::wrap(rhs as u128)
            }
        }

        impl<const M: $m> Sub<$t> for $name<M> {
            type Output = Self;
            #[inline]
            fn sub(self, rhs: $t) -> Self {
                self - Self::wrap(rhs as u128)
            }
        }

        impl<const M: $m> Mul<$t> for $name<M> {
            type Output = Self;
            #[inline]
            fn mul(self, rhs: $t) -> Self {
                self * Self::wrap(rhs as u128)
            }
        }

        impl<const M: $m> AddAssign for $name<M> {
            fn add_assign(&mut self, rhs: Self) {
                *self = *self + rhs;
            }
        }
        impl<const M: $m> SubAssign for $name<M> {
            fn sub_assign(&mut self, rhs: Self) {
                *self = *self - rhs;
            }
        }
        impl<const M: $m> MulAssign for $name<M> {
            fn mul_assign(&mut self, rhs: Self) {
                *self = *self * rhs;
            }
        }
        impl<const M: $m> AddAssign<$t> for $name<M> {
            fn add_assign(&mut self, rhs: $t) {
                *self = *self + rhs;
            }
        }
        impl<const M: $m> SubAssign<$t> for $name<M> {
            fn sub_assign(&mut self, rhs: $t) {
                *self = *self - rhs;
            }
        }

        impl<const M: $m> Neg for $name<M> {
            type Output = Self;
            fn neg(self) -> Self {
                Self::ZERO - self
            }
        }

        /// Ada's `not` on a modular type: `M - 1 - x`. For a power-of-two
        /// modulus this is the bitwise complement.
        impl<const M: $m> Not for $name<M> {
            type Output = Self;
            fn not(self) -> Self {
                Self(((M - 1) as $t) - self.0)
            }
        }

        /// Bitwise operations reduce modulo `M`, as in Ada.
        impl<const M: $m> BitAnd for $name<M> {
            type Output = Self;
            fn bitand(self, rhs: Self) -> Self {
                Self::wrap((self.0 & rhs.0) as u128)
            }
        }
        impl<const M: $m> BitOr for $name<M> {
            type Output = Self;
            fn bitor(self, rhs: Self) -> Self {
                Self::wrap((self.0 | rhs.0) as u128)
            }
        }
        impl<const M: $m> BitXor for $name<M> {
            type Output = Self;
            fn bitxor(self, rhs: Self) -> Self {
                Self::wrap((self.0 ^ rhs.0) as u128)
            }
        }

        impl<const M: $m> ClosedAdd for $name<M> {
            fn closed_add(self, rhs: Self) -> Self { self + rhs }
            fn closed_sub(self, rhs: Self) -> Self { self - rhs }
        }
        impl<const M: $m> ClosedMul for $name<M> {
            fn closed_mul(self, rhs: Self) -> Self { self * rhs }
        }
        impl<const M: $m> ClosedNeg for $name<M> {
            fn closed_neg(self) -> Self { -self }
        }

        impl<const M: $m> PartialEq<$t> for $name<M> {
            fn eq(&self, other: &$t) -> bool {
                self.0 == *other
            }
        }

        impl<const M: $m> PartialOrd<$t> for $name<M> {
            fn partial_cmp(&self, other: &$t) -> Option<core::cmp::Ordering> {
                self.0.partial_cmp(other)
            }
        }

        /// Sums modulo `M`.
        impl<const M: $m> core::iter::Sum for $name<M> {
            fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
                iter.fold(Self::ZERO, |a, b| a + b)
            }
        }

        impl<'a, const M: $m> core::iter::Sum<&'a $name<M>> for $name<M> {
            fn sum<I: Iterator<Item = &'a Self>>(iter: I) -> Self {
                iter.fold(Self::ZERO, |a, b| a + *b)
            }
        }

        /// Multiplies modulo `M`.
        impl<const M: $m> core::iter::Product for $name<M> {
            fn product<I: Iterator<Item = Self>>(iter: I) -> Self {
                iter.fold(Self::modulo(1), |a, b| a * b)
            }
        }

        impl<'a, const M: $m> core::iter::Product<&'a $name<M>> for $name<M> {
            fn product<I: Iterator<Item = &'a Self>>(iter: I) -> Self {
                iter.fold(Self::modulo(1), |a, b| a * *b)
            }
        }

        impl<const M: $m> fmt::Debug for $name<M> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}<{}>({})", stringify!($name), M, self.0)
            }
        }

        impl<const M: $m> fmt::Display for $name<M> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl<const M: $m> FromStr for $name<M> {
            type Err = ParseRangedError;
            /// An integer outside `0 .. M` (even outside the storage type) is
            /// a `Range` error carrying the value; like `new`, parsing does
            /// not wrap. Other text is an `Int` error.
            fn from_str(s: &str) -> Result<Self, ParseRangedError> {
                let v: i128 = s.parse().map_err(ParseRangedError::Int)?;
                if v >= 0 && (v as u128) < M as u128 {
                    Ok(Self(v as $t))
                } else {
                    Err(ParseRangedError::Range(RangeError { value: v, min: 0, max: (M - 1) as i128 }))
                }
            }
        }

        impl<const M: $m> From<$name<M>> for $t {
            fn from(v: $name<M>) -> $t {
                v.0
            }
        }

        impl<const M: $m> TryFrom<$t> for $name<M> {
            type Error = RangeError;
            fn try_from(v: $t) -> Result<Self, RangeError> {
                Self::new(v)
            }
        }

        impl<const M: $m> Discrete for $name<M> {
            const COUNT: usize = {
                let () = Self::VALID;
                assert!(M as u128 <= usize::MAX as u128, "modulus too large to be Discrete");
                M as usize
            };
            #[inline]
            fn index(self) -> usize {
                self.0 as usize
            }
            #[inline]
            fn from_index(index: usize) -> Option<Self> {
                (index < Self::COUNT).then(|| Self(index as $t))
            }
        }
    };
}

modular_type!(
    /// A `u8` modulo `M` (`M <= 256`): Ada's `type T is mod M`.
    ModU8,
    u8,
    u16
);
modular_type!(
    /// A `u16` modulo `M` (`M <= 65536`).
    ModU16,
    u16,
    u32
);
modular_type!(
    /// A `u32` modulo `M` (`M <= 2^32`).
    ModU32,
    u32,
    u64
);
modular_type!(
    /// A `u64` modulo `M` (`M <= 2^64`).
    ModU64,
    u64,
    u128
);
