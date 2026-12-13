//! Decimals as JSON numbers, for wire formats that already use them.
//!
//! By default a [`Decimal`] or
//! [`WideDecimal`] serializes as an exact string,
//! `"19.99"`. When a protocol has fixed the field as a number, put this
//! module on the field instead:
//!
//! ```
//! use adars::Decimal;
//! use serde::{Deserialize, Serialize};
//!
//! #[derive(Serialize, Deserialize)]
//! struct Charge {
//!     #[serde(with = "adars::serde_number")]
//!     amount_eur: Decimal<12, 2>,
//!     #[serde(with = "adars::serde_number::option", default)]
//!     tip_eur: Option<Decimal<12, 2>>,
//! }
//!
//! let c: Charge = serde_json::from_str(r#"{"amount_eur": 10.5, "tip_eur": null}"#).unwrap();
//! assert_eq!(c.amount_eur, Decimal::lit("10.50"));
//! assert_eq!(serde_json::to_string(&c).unwrap(), r#"{"amount_eur":10.5,"tip_eur":null}"#);
//!
//! // Reading still never rounds.
//! assert!(serde_json::from_str::<Charge>(r#"{"amount_eur": 10.005}"#).is_err());
//! ```
//!
//! Writing is exact or an error, never a silent loss. The value is written
//! as the `f64` whose shortest form is the value's digits, so the reader
//! gets back what was sent. A value with more significant digits than an
//! `f64` keeps (about 15) has no such `f64`, and serializing it fails with
//! an error that says to send a string. Every `Decimal` with `DIGITS <= 15`
//! always succeeds.
//!
//! ```
//! use adars::WideDecimal;
//! # use serde::Serialize;
//!
//! #[derive(Serialize)]
//! struct Transfer {
//!     #[serde(with = "adars::serde_number")]
//!     near: WideDecimal<36, 24>,
//! }
//!
//! let small = Transfer { near: WideDecimal::lit("1.5") };
//! assert_eq!(serde_json::to_string(&small).unwrap(), r#"{"near":1.5}"#);
//! let exact = Transfer { near: WideDecimal::lit("1.000000000000000000000001") };
//! let e = serde_json::to_string(&exact).unwrap_err().to_string();
//! assert!(e.contains("has no exact f64 form"), "{e}");
//! ```
//!
//! Reading accepts what the plain impl accepts in human-readable formats: a
//! number, an integer (whole units) or a string. In binary formats the
//! field is an `f64` both ways.

use core::marker::PhantomData;

use serde::de::{Deserialize, Deserializer};
use serde::ser::{Error as _, Serializer};

use crate::serde_impls::{DecimalLike, DecimalVisitor, from_f64, to_f64};
use crate::{Decimal, WideDecimal};

/// The decimal types this module handles: [`Decimal`] and [`WideDecimal`].
/// Sealed: it cannot be implemented outside adars.
pub trait NumberDecimal: DecimalLike {}

impl<const D: u32, const S: u32> NumberDecimal for Decimal<D, S> {}
impl<const D: u32, const S: u32> NumberDecimal for WideDecimal<D, S> {}

/// Serialize as a number. See the [module documentation](self).
///
/// # Errors
///
/// When no `f64` reads back as exactly this value, and whatever the
/// serializer reports.
pub fn serialize<T: NumberDecimal, S: Serializer>(v: &T, s: S) -> Result<S::Ok, S::Error> {
    let f = to_f64(v);
    match from_f64::<T, serde::de::value::Error>(f) {
        Ok(back) if back == *v => s.serialize_f64(f),
        _ => Err(S::Error::custom(format_args!(
            "decimal {v} has no exact f64 form; serialize it as a string"
        ))),
    }
}

/// Deserialize from a number, an integer or a string. See the
/// [module documentation](self).
///
/// # Errors
///
/// When the input is not a number of the type: too many fractional digits,
/// too many digits, or not a number.
pub fn deserialize<'de, T: NumberDecimal, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    if d.is_human_readable() {
        d.deserialize_any(DecimalVisitor(PhantomData))
    } else {
        from_f64(f64::deserialize(d)?)
    }
}

/// The same for an `Option` field: `None` is `null`. Add
/// `#[serde(default)]` to accept a missing field too.
pub mod option {
    use serde::de::{Deserialize, Deserializer};
    use serde::ser::Serializer;

    use super::NumberDecimal;

    /// Serialize `Some` as a number and `None` as `null`.
    ///
    /// # Errors
    ///
    /// As [`super::serialize`].
    pub fn serialize<T: NumberDecimal, S: Serializer>(
        v: &Option<T>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        struct Wrap<'a, T>(&'a T);
        impl<T: NumberDecimal> serde::Serialize for Wrap<'_, T> {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                super::serialize(self.0, s)
            }
        }
        match v {
            Some(v) => s.serialize_some(&Wrap(v)),
            None => s.serialize_none(),
        }
    }

    /// Deserialize `null` as `None`, anything else as [`super::deserialize`].
    ///
    /// # Errors
    ///
    /// As [`super::deserialize`].
    pub fn deserialize<'de, T: NumberDecimal, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<T>, D::Error> {
        struct Wrap<T>(T);
        impl<'de, T: NumberDecimal> Deserialize<'de> for Wrap<T> {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                super::deserialize(d).map(Wrap)
            }
        }
        Ok(Option::<Wrap<T>>::deserialize(d)?.map(|w| w.0))
    }
}
