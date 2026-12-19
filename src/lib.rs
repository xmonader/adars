#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![warn(
    clippy::must_use_candidate,
    clippy::return_self_not_must_use,
    clippy::missing_panics_doc,
    clippy::missing_errors_doc
)]
// Kani loop contracts are attributes on loops.
#![cfg_attr(
    all(kani, feature = "kani-loops"),
    feature(stmt_expr_attributes, proc_macro_hygiene)
)]
#![doc = include_str!("../README.md")]

// Every Rust example in the guide (docs/guide) runs as a doctest, so the
// guide cannot drift from the code.
#[cfg(doctest)]
mod guide {
    macro_rules! chapters {
        ($($name:ident => $file:literal),* $(,)?) => {$(
            #[doc = include_str!(concat!("../docs/guide/src/", $file))]
            mod $name {}
        )*};
    }
    chapters! {
        introduction => "introduction.md",
        getting_started => "getting-started.md",
        ranged => "ranged.md",
        distinct => "distinct.md",
        modular => "modular.md",
        decimal => "decimal.md",
        discrete => "discrete.md",
        subtypes => "subtypes.md",
        layout => "layout.md",
        contracts => "contracts.md",
        kani => "kani.md",
        ghost => "ghost.md",
        protected => "protected.md",
        rendezvous => "rendezvous.md",
        periodic => "periodic.md",
        case_study => "case-study.md",
        alternatives => "alternatives.md",
        limitations => "limitations.md",
    }
    // Needs the feature and the dev-dependencies: `cargo test --features serde`.
    #[cfg(feature = "serde")]
    #[doc = include_str!("../docs/guide/src/serde.md")]
    mod serde {}
}

// Lets the crate's own code use its derive macros, which expand to
// `::adars::...` paths.
extern crate self as adars;

mod darray;
pub mod decimal;
mod discrete;
mod distinct;
mod ghost;
pub mod layout;
pub mod modular;
pub mod ranged;
#[cfg(feature = "serde")]
mod serde_impls;
#[cfg(feature = "serde")]
pub mod serde_number;
mod subtype;
mod u256;

#[cfg(feature = "std")]
pub mod periodic;
#[cfg(all(kani, feature = "kani"))]
mod proofs;
#[cfg(feature = "std")]
mod protected;
#[cfg(feature = "std")]
pub mod rendezvous;

pub use darray::DArray;
pub use decimal::{Decimal, DecimalError, WideDecimal};
pub use discrete::{Discrete, DiscreteRange};
pub use distinct::{ClosedAdd, ClosedMul, ClosedNeg, Distinct, DistinctTag};
pub use ghost::Ghost;
pub use layout::{BitField, LayoutError};
pub use modular::{ModU8, ModU16, ModU32, ModU64};
pub use ranged::{
    ParseRangedError, RangeError, RangedI8, RangedI16, RangedI32, RangedI64, RangedIsize, RangedU8,
    RangedU16, RangedU32, RangedU64, RangedUsize,
};
pub use subtype::PredicateError;

#[cfg(feature = "std")]
pub use periodic::{Periodic, Tick, delay_until};
#[cfg(feature = "std")]
pub use protected::Protected;
#[cfg(feature = "std")]
pub use rendezvous::{CallError, Entry, Hub, Select, Selected};

/// `#[derive(Discrete)]` and `#[derive(BitField)]` for fieldless enums.
#[cfg(feature = "derive")]
pub use adars_derive::{BitField, Discrete};

/// Contracts: Ada's `Pre`, `Post` and `Type_Invariant` aspects.
#[cfg(feature = "derive")]
pub use adars_derive::{
    invariant, loop_invariant, loop_variant, loops, never_panics, post, pre, skip_invariant, total,
};

#[doc(hidden)]
#[cfg(feature = "derive")]
pub use adars_derive::{__kani_ensures, __kani_requires};

/// `distinct!`: Ada's `type T is new B`. See [`Distinct`].
#[cfg(feature = "derive")]
pub use adars_derive::distinct;

/// `#[layout(uN)]`: a record representation clause.
#[cfg(feature = "derive")]
pub use adars_derive::layout;

/// Support code for the macros. Not public API: exempt from semantic
/// versioning, like every `#[doc(hidden)]` item in this crate.
#[doc(hidden)]
pub mod __private {
    /// Runs a function body wrapped by `#[post]`. Taking `FnOnce` lets the
    /// body move captured values out, including `&mut` borrows.
    #[inline(always)]
    pub fn call_once<R>(f: impl FnOnce() -> R) -> R {
        f()
    }

    /// Fixes the output type of an `async fn` body wrapped by `#[post]`, so
    /// `?` inside it knows which error to convert to.
    #[inline(always)]
    pub fn output<R, F: core::future::Future<Output = R>>(f: F) -> F {
        f
    }
}
