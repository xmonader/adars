//! Arrays indexed by a discrete type: Ada's `array (Day) of Hours`.

use core::fmt;
use core::marker::PhantomData;
use core::ops::{Index, IndexMut};

use crate::{Discrete, DiscreteRange};

/// A fixed-size array indexed by a [`Discrete`] type `I` instead of `usize`.
///
/// Indexing with an `I` cannot go out of bounds, because every value of `I`
/// has a slot. `N` must equal `I::COUNT`. Stable Rust can't compute an array
/// length from a trait constant, so `N` is written out, but it is checked at
/// compile time:
///
/// ```compile_fail
/// use adars::{DArray, Discrete};
/// // bool has 2 values, not 3.
/// let a: DArray<bool, u8, 3> = DArray::filled(0);
/// ```
///
/// Use a pair `(Row, Col)` as `I` for a two-dimensional array.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DArray<I, T, const N: usize> {
    data: [T; N],
    _index: PhantomData<fn(I) -> I>,
}

impl<I: Discrete, T, const N: usize> DArray<I, T, N> {
    const CHECK: () = assert!(N == I::COUNT, "DArray: N must equal I::COUNT");

    /// Build each element from its index: Ada's `(for X in I => F (X))`.
    ///
    /// # Panics
    ///
    /// If `f` panics, or if `I`'s indexing is inconsistent (an index has no value).
    pub fn from_fn(mut f: impl FnMut(I) -> T) -> Self {
        let () = Self::CHECK;
        Self {
            data: core::array::from_fn(|i| {
                f(I::from_index(i).expect("Discrete::from_index broke its contract"))
            }),
            _index: PhantomData,
        }
    }

    /// Every element set to `value`: Ada's `(others => V)`.
    pub fn filled(value: T) -> Self
    where
        T: Clone,
    {
        Self::from_fn(|_| value.clone())
    }

    /// Wrap a plain array whose slots follow `I`'s order.
    pub fn from_array(data: [T; N]) -> Self {
        let () = Self::CHECK;
        Self {
            data,
            _index: PhantomData,
        }
    }

    /// The underlying array.
    pub fn into_array(self) -> [T; N] {
        self.data
    }

    /// The elements as a slice, in `I`'s order.
    pub fn as_slice(&self) -> &[T] {
        &self.data
    }

    /// The elements as a mutable slice, in `I`'s order.
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.data
    }

    /// The elements whose indices fall in `range`: Ada's slice `A (Mon .. Fri)`.
    pub fn slice(&self, range: DiscreteRange<I>) -> &[T] {
        if range.is_empty() {
            return &[];
        }
        &self.data[range.next..range.end]
    }

    /// The elements whose indices fall in `range`, mutably.
    pub fn slice_mut(&mut self, range: DiscreteRange<I>) -> &mut [T] {
        if range.is_empty() {
            return &mut [];
        }
        &mut self.data[range.next..range.end]
    }

    /// `(index, &element)` pairs, in order.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (I, &T)> + ExactSizeIterator {
        I::range().zip(self.data.iter())
    }

    /// `(index, &mut element)` pairs, in order.
    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = (I, &mut T)> + ExactSizeIterator {
        I::range().zip(self.data.iter_mut())
    }

    /// Transform every element, keeping the indexing.
    pub fn map<U>(self, f: impl FnMut(T) -> U) -> DArray<I, U, N> {
        DArray {
            data: self.data.map(f),
            _index: PhantomData,
        }
    }
}

impl<I: Discrete, T, const N: usize> Index<I> for DArray<I, T, N> {
    type Output = T;
    #[inline]
    fn index(&self, i: I) -> &T {
        &self.data[i.index()]
    }
}

impl<I: Discrete, T, const N: usize> IndexMut<I> for DArray<I, T, N> {
    #[inline]
    fn index_mut(&mut self, i: I) -> &mut T {
        &mut self.data[i.index()]
    }
}

impl<I: Discrete, T: Default, const N: usize> Default for DArray<I, T, N> {
    fn default() -> Self {
        Self::from_fn(|_| T::default())
    }
}

impl<I: Discrete + fmt::Debug, T: fmt::Debug, const N: usize> fmt::Debug for DArray<I, T, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<'a, I: Discrete, T, const N: usize> IntoIterator for &'a DArray<I, T, N> {
    type Item = (I, &'a T);
    type IntoIter = core::iter::Zip<DiscreteRange<I>, core::slice::Iter<'a, T>>;
    fn into_iter(self) -> Self::IntoIter {
        I::range().zip(self.data.iter())
    }
}
