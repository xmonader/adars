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
/// - Closed arithmetic `T op T -> T` for `+ - *` and unary `-`, plus their
///   assignment forms, when `B op B -> B` (decimal and modular types).
///   Ranged types do their arithmetic in the raw integer, so for a distinct
///   ranged type use `.get()` and convert back.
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

macro_rules! closed_ops {
    ($($trait:ident $method:ident $op:tt),*) => {$(
        impl<B: $trait<Output = B>, T> $trait for Distinct<B, T> {
            type Output = Self;
            fn $method(self, rhs: Self) -> Self {
                Self::new(self.0 $op rhs.0)
            }
        }
    )*};
}
closed_ops!(Add add +, Sub sub -, Mul mul *);

macro_rules! assign_ops {
    ($($trait:ident $method:ident),*) => {$(
        impl<B: $trait, T> $trait for Distinct<B, T> {
            fn $method(&mut self, rhs: Self) {
                self.0.$method(rhs.0)
            }
        }
    )*};
}
assign_ops!(AddAssign add_assign, SubAssign sub_assign, MulAssign mul_assign);

impl<B: Neg<Output = B>, T> Neg for Distinct<B, T> {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.0)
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
