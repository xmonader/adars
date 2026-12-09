//! Discrete types: a finite, ordered set of values with no gaps.

use core::iter::FusedIterator;
use core::marker::PhantomData;

/// A type with a finite, ordered, gap-free set of values: Ada's *discrete
/// types* (enumerations and integer ranges).
///
/// Ada attributes and their equivalents here:
///
/// | Ada             | adars                          |
/// |-----------------|--------------------------------|
/// | `T'First`       | [`T::first()`](Self::first)    |
/// | `T'Last`        | [`T::last()`](Self::last)      |
/// | `T'Succ (X)`    | [`x.succ()`](Self::succ)       |
/// | `T'Pred (X)`    | [`x.pred()`](Self::pred)       |
/// | `T'Pos (X)`     | [`x.index()`](Self::index) (0-based) |
/// | `T'Val (N)`     | [`T::from_index(n)`](Self::from_index) |
/// | `T'Range`       | [`T::range()`](Self::range)    |
/// | `A .. B`        | [`a.to(b)`](Self::to)          |
/// | `T'Range_Length`| [`T::COUNT`](Self::COUNT)      |
///
/// `succ` and `pred` return `None` past either end, where Ada raises
/// `Constraint_Error`.
///
/// # Contract
///
/// `index` and `from_index` must be inverse bijections between all values
/// and `0..COUNT`, and must agree with `Ord`: `a < b` exactly when
/// `a.index() < b.index()`. Derive it with `#[derive(Discrete)]` for
/// fieldless enums, or use the implementations for ranged integers,
/// small primitives and tuples.
pub trait Discrete: Copy + Ord + Sized {
    /// Number of values of the type.
    const COUNT: usize;

    /// Position of `self` among all values, in `0..COUNT`.
    fn index(self) -> usize;

    /// The value at position `index`, or `None` if `index >= COUNT`.
    fn from_index(index: usize) -> Option<Self>;

    /// The smallest value. Panics if the type has no values.
    #[must_use]
    fn first() -> Self {
        Self::from_index(0).expect("Discrete type has no values")
    }

    /// The largest value. Panics if the type has no values.
    fn last() -> Self {
        Self::COUNT
            .checked_sub(1)
            .and_then(Self::from_index)
            .expect("Discrete type has no values")
    }

    /// The next value, or `None` for the last one.
    fn succ(self) -> Option<Self> {
        Self::from_index(self.index() + 1)
    }

    /// The previous value, or `None` for the first one.
    fn pred(self) -> Option<Self> {
        self.index().checked_sub(1).and_then(Self::from_index)
    }

    /// Every value in order: Ada's `for X in T'Range loop`.
    #[must_use]
    fn range() -> DiscreteRange<Self> {
        DiscreteRange {
            next: 0,
            end: Self::COUNT,
            _t: PhantomData,
        }
    }

    /// The inclusive range `self ..= last`, empty if `last < self`: Ada's
    /// `A .. B`.
    fn to(self, last: Self) -> DiscreteRange<Self> {
        DiscreteRange::new(self, last)
    }
}

/// An inclusive range of values of a [`Discrete`] type. It iterates in both
/// directions and knows its exact length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DiscreteRange<T> {
    pub(crate) next: usize,
    pub(crate) end: usize,
    _t: PhantomData<fn() -> T>,
}

impl<T: Discrete> DiscreteRange<T> {
    /// `first ..= last`; empty when `last < first`, as in Ada.
    pub fn new(first: T, last: T) -> Self {
        let (next, end) = if first <= last {
            (first.index(), last.index() + 1)
        } else {
            (0, 0)
        };
        Self {
            next,
            end,
            _t: PhantomData,
        }
    }

    /// Whether `value` lies in the range: Ada's `X in A .. B`.
    pub fn contains(&self, value: T) -> bool {
        (self.next..self.end).contains(&value.index())
    }

    /// Whether the range has no values left.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.next >= self.end
    }
}

impl<T: Discrete> Iterator for DiscreteRange<T> {
    type Item = T;

    fn next(&mut self) -> Option<T> {
        if self.next < self.end {
            let value = T::from_index(self.next);
            self.next += 1;
            value
        } else {
            None
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.end.saturating_sub(self.next);
        (n, Some(n))
    }
}

impl<T: Discrete> DoubleEndedIterator for DiscreteRange<T> {
    fn next_back(&mut self) -> Option<T> {
        if self.next < self.end {
            self.end -= 1;
            T::from_index(self.end)
        } else {
            None
        }
    }
}

impl<T: Discrete> ExactSizeIterator for DiscreteRange<T> {}
impl<T: Discrete> FusedIterator for DiscreteRange<T> {}

impl Discrete for bool {
    const COUNT: usize = 2;
    fn index(self) -> usize {
        self as usize
    }
    fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

macro_rules! discrete_primitive {
    ($($t:ty),*) => {$(
        impl Discrete for $t {
            const COUNT: usize = 1 << <$t>::BITS;
            fn index(self) -> usize {
                (self as i64 - <$t>::MIN as i64) as usize
            }
            fn from_index(index: usize) -> Option<Self> {
                (index < Self::COUNT).then(|| (index as i64 + <$t>::MIN as i64) as $t)
            }
        }
    )*};
}
discrete_primitive!(u8, i8, u16, i16);

/// Pairs are discrete in lexicographic order, which makes
/// `DArray<(Row, Col), T, N>` a two-dimensional array.
impl<A: Discrete, B: Discrete> Discrete for (A, B) {
    const COUNT: usize = A::COUNT * B::COUNT;
    fn index(self) -> usize {
        self.0.index() * B::COUNT + self.1.index()
    }
    fn from_index(index: usize) -> Option<Self> {
        if index >= Self::COUNT {
            return None;
        }
        Some((
            A::from_index(index / B::COUNT)?,
            B::from_index(index % B::COUNT)?,
        ))
    }
}

/// Triples are discrete in lexicographic order.
impl<A: Discrete, B: Discrete, C: Discrete> Discrete for (A, B, C) {
    const COUNT: usize = A::COUNT * B::COUNT * C::COUNT;
    fn index(self) -> usize {
        (self.0.index() * B::COUNT + self.1.index()) * C::COUNT + self.2.index()
    }
    fn from_index(index: usize) -> Option<Self> {
        if index >= Self::COUNT {
            return None;
        }
        let (ab, c) = (index / C::COUNT, index % C::COUNT);
        let (a, b) = (ab / B::COUNT, ab % B::COUNT);
        Some((A::from_index(a)?, B::from_index(b)?, C::from_index(c)?))
    }
}
