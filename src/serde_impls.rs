//! `serde` support, behind the `serde` feature.
//!
//! Every value is checked on the way in, so data from the wire cannot
//! build a value its type forbids:
//!
//! - Ranged and modular types are their base integer. Deserializing one
//!   outside the range (or `>= M`) is an error, never clamped or wrapped.
//! - `Decimal` and `WideDecimal` are strings in human-readable formats
//!   (`"19.99"`, exact for every value), and their raw scaled integer in
//!   binary ones. They also read JSON numbers and integers, see below.
//! - `Distinct<B, T>` is `B`; `DArray<I, T, N>` is a sequence of exactly
//!   `N` elements in `I`'s order.

use core::fmt;
use core::marker::PhantomData;

use serde::de::{self, Deserialize, Deserializer, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeTuple, Serializer};

use crate::decimal::Writer;
use crate::{
    DArray, Decimal, DecimalError, Discrete, Distinct, ModU8, ModU16, ModU32, ModU64, RangedI8,
    RangedI16, RangedI32, RangedI64, RangedIsize, RangedU8, RangedU16, RangedU32, RangedU64,
    RangedUsize, WideDecimal,
};

// ------------------------------------------------------- ranged, modular

macro_rules! ranged {
    ($($name:ident: $t:ty),*) => {$(
        impl<const MIN: $t, const MAX: $t> Serialize for $name<MIN, MAX> {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                self.get().serialize(s)
            }
        }

        /// Fails for a value outside `MIN ..= MAX`.
        impl<'de, const MIN: $t, const MAX: $t> Deserialize<'de> for $name<MIN, MAX> {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = <$t>::deserialize(d)?;
                Self::new(v).map_err(de::Error::custom)
            }
        }
    )*};
}

ranged!(
    RangedI8: i8, RangedI16: i16, RangedI32: i32, RangedI64: i64, RangedIsize: isize,
    RangedU8: u8, RangedU16: u16, RangedU32: u32, RangedU64: u64, RangedUsize: usize
);

macro_rules! modular {
    ($($name:ident: $t:ty, $m:ty),*) => {$(
        impl<const M: $m> Serialize for $name<M> {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                self.get().serialize(s)
            }
        }

        /// Fails for a value `>= M`: data is checked, not reduced.
        impl<'de, const M: $m> Deserialize<'de> for $name<M> {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = <$t>::deserialize(d)?;
                Self::new(v).map_err(de::Error::custom)
            }
        }
    )*};
}

modular!(ModU8: u8, u16, ModU16: u16, u32, ModU32: u32, u64, ModU64: u64, u128);

// -------------------------------------------------------------- decimals

/// What a decimal type needs from its visitor.
/// Public in a private module: it seals `serde_number::NumberDecimal`.
pub trait DecimalLike: Sized + fmt::Display + PartialEq {
    const EXPECTING: &'static str;
    fn parse(s: &str) -> Result<Self, DecimalError>;
    fn from_i128(n: i128) -> Result<Self, DecimalError>;
}

impl<const D: u32, const S: u32> DecimalLike for Decimal<D, S> {
    const EXPECTING: &'static str = "a decimal number or a string holding one";
    fn parse(s: &str) -> Result<Self, DecimalError> {
        Self::parse(s)
    }
    fn from_i128(n: i128) -> Result<Self, DecimalError> {
        match i64::try_from(n) {
            Ok(n) => Self::from_int(n),
            Err(_) => Err(DecimalError::Overflow),
        }
    }
}

impl<const D: u32, const S: u32> DecimalLike for WideDecimal<D, S> {
    const EXPECTING: &'static str = "a decimal number or a string holding one";
    fn parse(s: &str) -> Result<Self, DecimalError> {
        Self::parse(s)
    }
    fn from_i128(n: i128) -> Result<Self, DecimalError> {
        Self::from_int(n)
    }
}

pub(crate) struct DecimalVisitor<T>(pub(crate) PhantomData<T>);

impl<T: DecimalLike> DecimalVisitor<T> {
    fn int<E: de::Error>(n: i128) -> Result<T, E> {
        T::from_i128(n).map_err(E::custom)
    }
}

impl<T: DecimalLike> Visitor<'_> for DecimalVisitor<T> {
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(T::EXPECTING)
    }

    fn visit_str<E: de::Error>(self, s: &str) -> Result<T, E> {
        T::parse(s).map_err(|e| E::custom(format_args!("{e}: {s:?}")))
    }

    fn visit_i64<E: de::Error>(self, n: i64) -> Result<T, E> {
        Self::int(n as i128)
    }

    fn visit_u64<E: de::Error>(self, n: u64) -> Result<T, E> {
        Self::int(n as i128)
    }

    fn visit_i128<E: de::Error>(self, n: i128) -> Result<T, E> {
        Self::int(n)
    }

    fn visit_u128<E: de::Error>(self, n: u128) -> Result<T, E> {
        match i128::try_from(n) {
            Ok(n) => Self::int(n),
            Err(_) => Err(E::custom(DecimalError::Overflow)),
        }
    }

    /// A float is read through its shortest decimal form, the digits that
    /// were written in the source (`0.07` is `"0.07"`, not
    /// `0.07000000000000000666`). Too many fractional digits is an error,
    /// as for text.
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<T, E> {
        from_f64(v)
    }
}

/// A decimal from a float, read through the float's shortest decimal form.
pub(crate) fn from_f64<T: DecimalLike, E: de::Error>(v: f64) -> Result<T, E> {
    if !v.is_finite() {
        return Err(E::custom(DecimalError::Syntax));
    }
    let mut buf = [0u8; 64];
    let mut w = Writer {
        buf: &mut buf,
        len: 0,
    };
    // `{}` on f64 prints the shortest round-trip form, without an
    // exponent. Longer than the buffer means far outside any decimal
    // type's range or precision.
    if fmt::write(&mut w, format_args!("{v}")).is_err() {
        let e = if v.abs() >= 1.0 {
            DecimalError::Overflow
        } else {
            DecimalError::TooPrecise
        };
        return Err(E::custom(e));
    }
    let len = w.len;
    let text = core::str::from_utf8(&buf[..len]).map_err(E::custom)?;
    T::parse(text).map_err(|e| E::custom(format_args!("{e}: {text}")))
}

/// The `f64` nearest to `v`, correctly rounded (through its exact digits).
pub(crate) fn to_f64<T: DecimalLike>(v: &T) -> f64 {
    let mut buf = [0u8; 64];
    let mut w = Writer {
        buf: &mut buf,
        len: 0,
    };
    if fmt::write(&mut w, format_args!("{v}")).is_err() {
        return f64::NAN;
    }
    let len = w.len;
    core::str::from_utf8(&buf[..len])
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or(f64::NAN)
}

macro_rules! decimal {
    ($name:ident, $raw:ty) => {
        impl<const D: u32, const S: u32> Serialize for $name<D, S> {
            fn serialize<Ser: Serializer>(&self, s: Ser) -> Result<Ser::Ok, Ser::Error> {
                if s.is_human_readable() {
                    s.collect_str(self)
                } else {
                    self.raw().serialize(s)
                }
            }
        }

        /// Reads a string (`"19.99"`), an integer or a float in
        /// human-readable formats, and the raw scaled integer in binary ones.
        /// Never rounds: too many fractional digits is an error.
        impl<'de, const D: u32, const S: u32> Deserialize<'de> for $name<D, S> {
            fn deserialize<De: Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
                if d.is_human_readable() {
                    d.deserialize_any(DecimalVisitor(PhantomData))
                } else {
                    let raw = <$raw>::deserialize(d)?;
                    Self::from_raw(raw).map_err(de::Error::custom)
                }
            }
        }
    };
}

decimal!(Decimal, i64);
decimal!(WideDecimal, i128);

// ------------------------------------------------------ distinct, DArray

/// The base value, unchanged.
impl<B: Serialize, T> Serialize for Distinct<B, T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

/// The base value, with the base type's checks.
impl<'de, B: Deserialize<'de>, T> Deserialize<'de> for Distinct<B, T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        B::deserialize(d).map(Distinct::new)
    }
}

/// A sequence of `N` elements in index order, like `[T; N]`.
impl<I: Discrete, T: Serialize, const N: usize> Serialize for DArray<I, T, N> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut t = s.serialize_tuple(N)?;
        for v in self.as_slice() {
            t.serialize_element(v)?;
        }
        t.end()
    }
}

/// Exactly `N` elements; fewer or more is an error.
impl<'de, I: Discrete, T: Deserialize<'de>, const N: usize> Deserialize<'de> for DArray<I, T, N> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<I, T, const N: usize>(PhantomData<fn() -> (I, T)>);

        impl<'de, I: Discrete, T: Deserialize<'de>, const N: usize> Visitor<'de> for V<I, T, N> {
            type Value = DArray<I, T, N>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a sequence of {N} elements")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut slots: [Option<T>; N] = core::array::from_fn(|_| None);
                for (i, slot) in slots.iter_mut().enumerate() {
                    *slot = Some(
                        seq.next_element()?
                            .ok_or_else(|| de::Error::invalid_length(i, &self))?,
                    );
                }
                if seq.next_element::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::invalid_length(N + 1, &self));
                }
                Ok(DArray::from_array(slots.map(|v| match v {
                    Some(v) => v,
                    None => unreachable!("every slot was filled above"),
                })))
            }
        }

        d.deserialize_tuple(N, V(PhantomData))
    }
}
