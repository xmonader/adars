//! Distinct types: Ada's `type Meters is new Float`.

use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::iter::Sum;
use core::marker::PhantomData;
use core::ops::{Add, AddAssign, Deref, Div, Mul, MulAssign, Neg, Sub, SubAssign};
use core::str::FromStr;

use crate::{BitField, Discrete};

/// The name of a distinct type. Implemented by the tag types that
/// `distinct!` generates.
pub trait DistinctTag {
    /// The declared type name, used by `Debug`.
    const NAME: &'static str;
}

/// A new type with `B`'s representation and operations that cannot be mixed
/// with `B` or with any other distinct type: Ada's `type T is new B`, as
/// opposed to a type alias (Ada's `subtype`).
///
/// Declare one with `distinct!`. It creates a unique `Tag`, a type alias,
/// and a constructor function with the type's name, so conversion reads as
/// in Ada:
///
/// ```
/// use adars::{distinct, Decimal, Discrete, DArray, RangedI8};
///
/// distinct! {
///     /// Lengths in metres.
///     pub type Meters is new Decimal<9, 3>;
///     pub type Feet is new Decimal<9, 3>;
///     pub type Floor is new RangedI8<-2, 10>;
/// }
///
/// let a = Meters(Decimal::lit("1.500"));          // explicit conversion
/// let b = Meters(Decimal::lit("2.250"));
/// let total: Meters = a + b;                      // closed: Meters + Meters = Meters
/// assert_eq!(total.to_string(), "3.750");
/// assert_eq!((total * 2).to_string(), "7.500");
/// let raw: Decimal<9, 3> = total.0;               // and back
///
/// assert!(!total.is_negative());                  // base methods via Deref
/// let up = Floor(RangedI8::lit::<9>()) + Floor(RangedI8::lit::<1>());
/// assert_eq!(up.get(), 10);                       // Floor + Floor = Floor, range-checked
/// let mut calls: DArray<Floor, u32, 13> = DArray::default();
/// calls[Floor(RangedI8::lit::<3>())] += 1;        // a distinct index type
/// assert_eq!(Floor::COUNT, 13);
/// ```
///
/// Mixing distinct types is a compile error:
///
/// ```compile_fail
/// use adars::{distinct, Decimal};
/// distinct! {
///     pub type Meters is new Decimal<9, 3>;
///     pub type Feet is new Decimal<9, 3>;
/// }
/// let oops = Meters(Decimal::lit("1")) + Feet(Decimal::lit("1"));
/// ```
///
/// So is passing the base type where the distinct one is expected:
///
/// ```compile_fail
/// use adars::{distinct, Decimal};
/// distinct! { pub type Meters is new Decimal<9, 3>; }
/// fn climb(height: Meters) {}
/// climb(Decimal::lit("1"));
/// ```
///
/// Each trait is available only when `B` provides it:
///
/// - `Clone`, `Copy`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Hash`,
///   `Default`, `Debug`, `Display`, `FromStr`, `Sum`, and
///   `Deref<Target = B>`.
/// - Closed arithmetic `T op T -> T` for `+ - *`, unary `-` and the
///   assignment forms, through [`ClosedAdd`], [`ClosedMul`] and
///   [`ClosedNeg`]. Ranged bases work as in Ada: the operation runs in the
///   base type and the result is range-checked, panicking if it falls
///   outside (`Constraint_Error`).
/// - Scaling `T * i64` and `T / i64` when `B` supports it.
/// - `Discrete` and `BitField`, so a distinct type can index a
///   [`DArray`](crate::DArray) or be a field of a [`#[layout]`](macro@crate::layout).
#[repr(transparent)]
pub struct Distinct<B, Tag>(pub B, PhantomData<fn() -> Tag>);

impl<B, T> Distinct<B, T> {
    /// Convert from the base type.
    pub const fn new(base: B) -> Self {
        Distinct(base, PhantomData)
    }

    /// Convert back to the base type.
    pub fn into_inner(self) -> B {
        self.0
    }
}

impl<B, T> Deref for Distinct<B, T> {
    type Target = B;
    fn deref(&self) -> &B {
        &self.0
    }
}

impl<B: Clone, T> Clone for Distinct<B, T> {
    fn clone(&self) -> Self {
        Self::new(self.0.clone())
    }
}
impl<B: Copy, T> Copy for Distinct<B, T> {}

impl<B: PartialEq, T> PartialEq for Distinct<B, T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl<B: Eq, T> Eq for Distinct<B, T> {}

impl<B: PartialOrd, T> PartialOrd for Distinct<B, T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.0.partial_cmp(&other.0)
    }
}
impl<B: Ord, T> Ord for Distinct<B, T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

impl<B: Hash, T> Hash for Distinct<B, T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state)
    }
}

impl<B: Default, T> Default for Distinct<B, T> {
    fn default() -> Self {
        Self::new(B::default())
    }
}

impl<B: fmt::Debug, T: DistinctTag> fmt::Debug for Distinct<B, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple(T::NAME).field(&self.0).finish()
    }
}

impl<B: fmt::Display, T> fmt::Display for Distinct<B, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<B: FromStr, T> FromStr for Distinct<B, T> {
    type Err = B::Err;
    fn from_str(s: &str) -> Result<Self, B::Err> {
        s.parse().map(Self::new)
    }
}

/// Addition and subtraction that stay in the type: what `+` and `-` on a
/// distinct type use.
///
/// - Decimal and modular types keep their own rules (overflow error,
///   wrap-around).
/// - Ranged types compute in the base type and check the range of the
///   result, panicking like Ada's `Constraint_Error`.
/// - Primitive numbers follow Rust's operators.
///
/// Implement it for your own type to give its distinct types `+` and `-`.
pub trait ClosedAdd: Sized {
    /// `self + rhs`, as a value of the same type.
    #[must_use]
    fn closed_add(self, rhs: Self) -> Self;
    /// `self - rhs`, as a value of the same type.
    #[must_use]
    fn closed_sub(self, rhs: Self) -> Self;
}

/// Multiplication that stays in the type: what `*` on a distinct type uses.
///
/// Decimal types do not implement it. As in Ada, a product of two
/// decimals needs an explicit result type (`Decimal::mul`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no multiplication that stays in the type",
    label = "a distinct type over `{Self}` cannot be multiplied by itself",
    note = "a product of two decimals needs an explicit result scale: multiply the bases with `Decimal::mul` and wrap the result",
    note = "scaling by a plain integer works: `x * 3`"
)]
pub trait ClosedMul: Sized {
    /// `self * rhs`, as a value of the same type.
    #[must_use]
    fn closed_mul(self, rhs: Self) -> Self;
}

/// Negation that stays in the type: what unary `-` on a distinct type uses.
pub trait ClosedNeg: Sized {
    /// `-self`, as a value of the same type.
    #[must_use]
    fn closed_neg(self) -> Self;
}

macro_rules! closed_primitive {
    (signed: $($t:ty),*) => {$(
        closed_primitive!($t);
        impl ClosedNeg for $t {
            fn closed_neg(self) -> Self { -self }
        }
    )*};
    (unsigned: $($t:ty),*) => {$( closed_primitive!($t); )*};
    ($t:ty) => {
        impl ClosedAdd for $t {
            fn closed_add(self, rhs: Self) -> Self { self + rhs }
            fn closed_sub(self, rhs: Self) -> Self { self - rhs }
        }
        impl ClosedMul for $t {
            fn closed_mul(self, rhs: Self) -> Self { self * rhs }
        }
    };
}
closed_primitive!(signed: i8, i16, i32, i64, i128, isize, f32, f64);
closed_primitive!(unsigned: u8, u16, u32, u64, u128, usize);

impl<B: ClosedAdd, T> Add for Distinct<B, T> {
    type Output = Self;
    #[track_caller]
    fn add(self, rhs: Self) -> Self {
        Self::new(self.0.closed_add(rhs.0))
    }
}

impl<B: ClosedAdd, T> Sub for Distinct<B, T> {
    type Output = Self;
    #[track_caller]
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.0.closed_sub(rhs.0))
    }
}

impl<B: ClosedMul, T> Mul for Distinct<B, T> {
    type Output = Self;
    #[track_caller]
    fn mul(self, rhs: Self) -> Self {
        Self::new(self.0.closed_mul(rhs.0))
    }
}

impl<B: ClosedNeg, T> Neg for Distinct<B, T> {
    type Output = Self;
    #[track_caller]
    fn neg(self) -> Self {
        Self::new(self.0.closed_neg())
    }
}

impl<B: ClosedAdd + Copy, T> AddAssign for Distinct<B, T> {
    #[track_caller]
    fn add_assign(&mut self, rhs: Self) {
        self.0 = self.0.closed_add(rhs.0);
    }
}

impl<B: ClosedAdd + Copy, T> SubAssign for Distinct<B, T> {
    #[track_caller]
    fn sub_assign(&mut self, rhs: Self) {
        self.0 = self.0.closed_sub(rhs.0);
    }
}

impl<B: ClosedMul + Copy, T> MulAssign for Distinct<B, T> {
    #[track_caller]
    fn mul_assign(&mut self, rhs: Self) {
        self.0 = self.0.closed_mul(rhs.0);
    }
}

impl<B: Mul<i64, Output = B>, T> Mul<i64> for Distinct<B, T> {
    type Output = Self;
    fn mul(self, rhs: i64) -> Self {
        Self::new(self.0 * rhs)
    }
}

impl<B: Div<i64, Output = B>, T> Div<i64> for Distinct<B, T> {
    type Output = Self;
    fn div(self, rhs: i64) -> Self {
        Self::new(self.0 / rhs)
    }
}

impl<B: Sum, T> Sum for Distinct<B, T> {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        Self::new(iter.map(|v| v.0).sum())
    }
}

impl<B: Discrete, T> Discrete for Distinct<B, T> {
    const COUNT: usize = B::COUNT;
    fn index(self) -> usize {
        self.0.index()
    }
    fn from_index(index: usize) -> Option<Self> {
        B::from_index(index).map(Self::new)
    }
}

impl<B: BitField, T> BitField for Distinct<B, T> {
    const BITS: u32 = B::BITS;
    fn to_raw(self) -> u64 {
        self.0.to_raw()
    }
    fn from_raw(raw: u64) -> Option<Self> {
        B::from_raw(raw).map(Self::new)
    }
}
