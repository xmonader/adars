#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![doc = include_str!("../README.md")]

mod darray;
pub mod decimal;
mod discrete;
pub mod modular;
pub mod ranged;
mod subtype;

#[cfg(feature = "std")]
mod protected;

pub use darray::DArray;
pub use decimal::{Decimal, DecimalError};
pub use discrete::{Discrete, DiscreteRange};
pub use modular::{ModU8, ModU16, ModU32, ModU64};
pub use ranged::{
    ParseRangedError, RangeError, RangedI8, RangedI16, RangedI32, RangedI64, RangedIsize, RangedU8, RangedU16,
    RangedU32, RangedU64, RangedUsize,
};
pub use subtype::PredicateError;

#[cfg(feature = "std")]
pub use protected::Protected;

/// `#[derive(Discrete)]` for fieldless enums.
#[cfg(feature = "derive")]
pub use adars_derive::Discrete;

/// Contracts: Ada's `Pre`, `Post` and `Type_Invariant` aspects.
#[cfg(feature = "derive")]
pub use adars_derive::{invariant, post, pre};

/// Support code for the macros. Not public API.
#[doc(hidden)]
pub mod __private {
    /// Runs a function body wrapped by `#[post]`. Taking `FnOnce` lets the
    /// body move captured values out, including `&mut` borrows.
    #[inline(always)]
    pub fn call_once<R>(f: impl FnOnce() -> R) -> R {
        f()
    }
}
