#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![doc = include_str!("../README.md")]

mod darray;
mod discrete;
pub mod ranged;
mod subtype;

#[cfg(feature = "std")]
mod protected;

pub use darray::DArray;
pub use discrete::{Discrete, DiscreteRange};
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
