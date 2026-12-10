//! Representation clauses: a bit layout declared next to, but separate from,
//! the logical type.
//!
//! ```ada
//! type Status is record
//!    Mode  : Mode_Type;
//!    Ready : Boolean;
//!    Prio  : Priority;
//! end record;
//! for Status use record
//!    Mode  at 0 range 0 .. 3;
//!    Ready at 0 range 4 .. 4;
//!    Prio  at 0 range 5 .. 7;
//! end record;
//! ```
//!
//! becomes a plain struct with `#[layout(u8)]` and one `#[bits(..)]` per
//! field. `from_bits` checks every field, like Ada's `X'Valid`: an enum code
//! with no variant or a value outside a range is rejected, never passed
//! along. Bits are numbered from the least significant (Ada's
//! `Low_Order_First`).
//!
//! ```
//! use adars::{layout, BitField, RangedU8};
//!
//! #[derive(Clone, Copy, Debug, PartialEq, BitField)]
//! enum Mode { Idle = 0, Run = 1, Sleep = 4 }   // enumeration representation clause
//!
//! #[layout(u8)]
//! #[derive(Debug, PartialEq)]
//! struct Status {
//!     #[bits(0..=2)] mode: Mode,
//!     #[bits(3)]     ready: bool,
//!     #[bits(4..=7)] prio: RangedU8<1, 9>,
//! }
//!
//! let s = Status { mode: Mode::Sleep, ready: true, prio: RangedU8::lit::<9>() };
//! assert_eq!(s.to_bits(), 0b1001_1_100);
//! assert_eq!(Status::from_bits(0b1001_1_100).unwrap(), s);
//! assert!(Status::from_bits(0b1001_1_010).is_err()); // mode code 2: not 'Valid
//! assert!(Status::from_bits(0b1111_1_100).is_err()); // prio 15: not 'Valid
//! ```
//!
//! Layout mistakes are compile errors. Overlapping fields:
//!
//! ```compile_fail
//! #[adars::layout(u8)]
//! struct S { #[bits(0..=3)] a: u8, #[bits(3..=4)] b: bool }
//! ```
//!
//! A field too narrow for its type:
//!
//! ```compile_fail
//! #[adars::layout(u16)]
//! struct S { #[bits(0..=6)] a: u8 }
//! ```
//!
//! A field outside the storage word:
//!
//! ```compile_fail
//! #[adars::layout(u8)]
//! struct S { #[bits(7..=8)] a: bool }
//! ```
//!
//! A field with no position:
//!
//! ```compile_fail
//! #[adars::layout(u8)]
//! struct S { a: bool }
//! ```

use core::fmt;

use crate::{ModU8, ModU16, ModU32, ModU64};
use crate::{
    RangedI8, RangedI16, RangedI32, RangedI64, RangedIsize, RangedU8, RangedU16, RangedU32,
    RangedU64, RangedUsize,
};

/// A type that can live in a bit field of a [`#[layout]`](macro@crate::layout)
/// struct.
///
/// `to_raw` gives the field's bits, right-aligned, using at most `BITS`
/// bits. `from_raw` is the validity check: it returns `None` for bit
/// patterns that are not a value of the type.
pub trait BitField: Copy + Sized {
    /// Bits needed to store every value.
    const BITS: u32;
    /// The value's bits, right-aligned.
    fn to_raw(self) -> u64;
    /// The value with these bits, or `None` if they encode no value.
    fn from_raw(raw: u64) -> Option<Self>;
}

/// Bits needed to hold every unsigned value up to `max`.
#[must_use]
pub const fn bits_for(max: u64) -> u32 {
    u64::BITS - max.leading_zeros()
}

/// Bits needed to hold `min ..= max` in two's complement, or unsigned when
/// `min >= 0`.
#[must_use]
pub const fn bits_for_range(min: i64, max: i64) -> u32 {
    if min >= 0 {
        return bits_for(max as u64);
    }
    let neg = bits_for(!min as u64) + 1; // -min - 1, plus a sign bit
    let pos = if max >= 0 {
        bits_for(max as u64) + 1
    } else {
        1
    };
    if neg > pos { neg } else { pos }
}

const fn mask(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

/// Field width for an enum's codes (used by `#[derive(BitField)]`):
/// unsigned when no code is negative, otherwise two's complement.
#[doc(hidden)]
#[must_use]
pub const fn enum_bits(codes: &[i128]) -> u32 {
    let (mut min, mut max) = (0i128, 0i128);
    let mut i = 0;
    while i < codes.len() {
        if codes[i] < min {
            min = codes[i];
        }
        if codes[i] > max {
            max = codes[i];
        }
        i += 1;
    }
    if min >= 0 {
        bits_for(max as u64)
    } else {
        bits_for_range(min as i64, max as i64)
    }
}

/// An enum code as a raw field value of `bits` bits (used by
/// `#[derive(BitField)]`): negative codes in two's complement.
#[doc(hidden)]
#[must_use]
pub const fn enum_raw(code: i128, bits: u32) -> u64 {
    (code as u64) & mask(bits)
}

/// Sign-extend the low `bits` bits of `raw`.
const fn sign_extend(raw: u64, bits: u32) -> i64 {
    if bits == 0 {
        return 0;
    }
    let shift = 64 - bits;
    ((raw << shift) as i64) >> shift
}

/// Raw bits failed a field's validity check: Ada's `X'Valid` was false.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayoutError {
    /// The struct being decoded.
    pub record: &'static str,
    /// The field whose bits were invalid.
    pub field: &'static str,
    /// The field's raw bits.
    pub raw: u64,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid bits {:#x} for field `{}` of `{}`",
            self.raw, self.field, self.record
        )
    }
}

impl core::error::Error for LayoutError {}

impl BitField for bool {
    const BITS: u32 = 1;
    fn to_raw(self) -> u64 {
        self as u64
    }
    fn from_raw(raw: u64) -> Option<Self> {
        match raw {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

macro_rules! bitfield_unsigned {
    ($($t:ty),*) => {$(
        impl BitField for $t {
            const BITS: u32 = <$t>::BITS;
            fn to_raw(self) -> u64 {
                self as u64
            }
            fn from_raw(raw: u64) -> Option<Self> {
                <$t>::try_from(raw).ok()
            }
        }
    )*};
}
bitfield_unsigned!(u8, u16, u32, u64);

macro_rules! bitfield_signed {
    ($($t:ty),*) => {$(
        /// Two's complement.
        impl BitField for $t {
            const BITS: u32 = <$t>::BITS;
            fn to_raw(self) -> u64 {
                (self as i64 as u64) & mask(Self::BITS)
            }
            fn from_raw(raw: u64) -> Option<Self> {
                if raw > mask(Self::BITS) {
                    return None;
                }
                Some(sign_extend(raw, Self::BITS) as $t)
            }
        }
    )*};
}
bitfield_signed!(i8, i16, i32, i64);

macro_rules! bitfield_ranged_unsigned {
    ($($name:ident $t:ty),*) => {$(
        /// The value itself, in as few bits as `MAX` needs.
        impl<const MIN: $t, const MAX: $t> BitField for $name<MIN, MAX> {
            const BITS: u32 = bits_for(MAX as u64);
            fn to_raw(self) -> u64 {
                self.get() as u64
            }
            fn from_raw(raw: u64) -> Option<Self> {
                Self::new(<$t>::try_from(raw).ok()?).ok()
            }
        }
    )*};
}
// `usize` is at most 64 bits on every Rust target, and the field width
// comes from `MAX`, so the layout is the same on every platform that can
// hold the range.
bitfield_ranged_unsigned!(RangedU8 u8, RangedU16 u16, RangedU32 u32, RangedU64 u64, RangedUsize usize);

macro_rules! bitfield_ranged_signed {
    ($($name:ident $t:ty),*) => {$(
        /// The value itself: unsigned when `MIN >= 0`, otherwise two's
        /// complement in as few bits as the range needs.
        impl<const MIN: $t, const MAX: $t> BitField for $name<MIN, MAX> {
            const BITS: u32 = bits_for_range(MIN as i64, MAX as i64);
            fn to_raw(self) -> u64 {
                (self.get() as i64 as u64) & mask(Self::BITS)
            }
            fn from_raw(raw: u64) -> Option<Self> {
                if raw > mask(Self::BITS) {
                    return None;
                }
                let v = if MIN >= 0 { raw as i64 } else { sign_extend(raw, Self::BITS) };
                Self::new(<$t>::try_from(v).ok()?).ok()
            }
        }
    )*};
}
bitfield_ranged_signed!(RangedI8 i8, RangedI16 i16, RangedI32 i32, RangedI64 i64, RangedIsize isize);

macro_rules! bitfield_modular {
    ($($name:ident $t:ty, $m:ty);*) => {$(
        impl<const M: $m> BitField for $name<M> {
            const BITS: u32 = bits_for((M - 1) as u64);
            fn to_raw(self) -> u64 {
                self.get() as u64
            }
            fn from_raw(raw: u64) -> Option<Self> {
                Self::new(<$t>::try_from(raw).ok()?).ok()
            }
        }
    )*};
}
bitfield_modular!(ModU8 u8, u16; ModU16 u16, u32; ModU32 u32, u64; ModU64 u64, u128);

/// Support for the generated code. Not public API.
#[doc(hidden)]
#[must_use]
pub const fn __mask(bits: u32) -> u64 {
    mask(bits)
}
