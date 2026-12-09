//! Compile-time checks of the public API's auto traits and common derives:
//! a change that drops one fails this file instead of a user's build.

use std::fmt::{Debug, Display};
use std::hash::Hash;

use adars::*;

fn send_sync<T: Send + Sync>() {}
fn send<T: Send>() {}
fn value_type<T: Copy + Debug + Display + Eq + Ord + Hash + Send + Sync>() {}
fn defaulted<T: Default>() {}
fn error_type<T: std::error::Error + Send + Sync + 'static>() {}

#[test]
fn value_types_are_plain_data() {
    value_type::<RangedI32<-5, 5>>();
    value_type::<RangedU64<0, 9>>();
    value_type::<ModU8<24>>();
    value_type::<ModU64<1000>>();
    value_type::<Decimal<9, 2>>();
    // Modular and decimal types default to zero, always in range. Ranged
    // types have no `Default`: zero may be outside the range, and Ada leaves
    // scalars uninitialized rather than guess.
    defaulted::<ModU8<24>>();
    defaulted::<Decimal<9, 2>>();
    send_sync::<DArray<bool, String, 2>>();
    send_sync::<Distinct<u32, ()>>();
}

#[test]
fn errors_are_std_errors() {
    error_type::<RangeError>();
    error_type::<ParseRangedError>();
    error_type::<DecimalError>();
    error_type::<LayoutError>();
    error_type::<PredicateError<u8>>();
    error_type::<CallError<String>>();
}

#[test]
fn tasking_types_cross_threads() {
    send_sync::<Protected<Vec<u8>>>();
    send::<Hub>();
    send_sync::<Entry<String, Vec<u8>>>();
    send::<Periodic>();
    send_sync::<Tick>();
}

/// Distinct types are as Copy/Hash/Ord as their base, without extra bounds
/// on the tag.
#[test]
fn distinct_inherits_from_its_base() {
    struct NotCopyTag;
    fn copy_hash_ord<T: Copy + Hash + Ord + Send + Sync>() {}
    copy_hash_ord::<Distinct<u16, NotCopyTag>>();
}
