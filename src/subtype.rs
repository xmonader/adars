//! Subtypes with predicates: Ada's `Static_Predicate` and `Dynamic_Predicate`.

use core::fmt;

/// A value failed a subtype's predicate: Ada's `Assertion_Error` on a
/// predicate check. It hands the rejected value back.
#[derive(Clone, PartialEq, Eq)]
pub struct PredicateError<T> {
    /// The rejected value.
    pub value: T,
    /// Name of the subtype whose predicate failed.
    pub subtype: &'static str,
}

impl<T: fmt::Debug> fmt::Debug for PredicateError<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PredicateError")
            .field("value", &self.value)
            .field("subtype", &self.subtype)
            .finish()
    }
}

impl<T: fmt::Debug> fmt::Display for PredicateError<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} fails the predicate of subtype {}",
            self.value, self.subtype
        )
    }
}

impl<T: fmt::Debug> core::error::Error for PredicateError<T> {}

/// Declare subtypes: a base type plus a predicate that every value must
/// satisfy.
///
/// ```
/// use adars::{subtype, RangedU8};
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
/// pub enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }
///
/// subtype! {
///     /// Ada: `subtype Weekend is Day with Static_Predicate => Weekend in Sat | Sun;`
///     #[derive(Clone, Copy, Debug, PartialEq)]
///     pub subtype Weekend is Day where |d| matches!(d, Day::Sat | Day::Sun);
///
///     /// A ranged base with an extra rule on top.
///     #[derive(Clone, Copy, Debug)]
///     pub subtype EvenPercent is RangedU8<0, 100> where |p| p.get() % 2 == 0;
/// }
///
/// assert!(Weekend::new(Day::Sun).is_ok());
/// assert!(Weekend::new(Day::Mon).is_err());
/// let p = EvenPercent::new(RangedU8::lit::<42>()).unwrap();
/// assert_eq!(p.get(), 42);
/// ```
///
/// The predicate receives `&Base`. Each subtype is a newtype with `new`,
/// `predicate`, `into_inner`, `Deref<Target = Base>`, `AsRef<Base>`,
/// `TryFrom<Base>` and `From<Subtype> for Base`. Derive anything else
/// through attributes.
#[macro_export]
macro_rules! subtype {
    ($(
        $(#[$meta:meta])*
        $vis:vis subtype $name:ident is $base:ty where |$v:ident| $pred:expr;
    )*) => {$(
        $(#[$meta])*
        $vis struct $name($base);

        impl $name {
            /// The subtype's predicate.
            #[allow(clippy::trivially_copy_pass_by_ref, clippy::ptr_arg)]
            pub fn predicate($v: &$base) -> bool {
                $pred
            }

            /// Check `value` against the predicate.
            pub fn new(value: $base) -> ::core::result::Result<Self, $crate::PredicateError<$base>> {
                if Self::predicate(&value) {
                    ::core::result::Result::Ok(Self(value))
                } else {
                    ::core::result::Result::Err($crate::PredicateError {
                        value,
                        subtype: ::core::stringify!($name),
                    })
                }
            }

            /// The underlying base value.
            pub fn into_inner(self) -> $base {
                self.0
            }
        }

        impl ::core::ops::Deref for $name {
            type Target = $base;
            fn deref(&self) -> &$base {
                &self.0
            }
        }

        impl ::core::convert::AsRef<$base> for $name {
            fn as_ref(&self) -> &$base {
                &self.0
            }
        }

        impl ::core::convert::TryFrom<$base> for $name {
            type Error = $crate::PredicateError<$base>;
            fn try_from(value: $base) -> ::core::result::Result<Self, Self::Error> {
                Self::new(value)
            }
        }

        impl ::core::convert::From<$name> for $base {
            fn from(value: $name) -> $base {
                value.0
            }
        }
    )*};
}
