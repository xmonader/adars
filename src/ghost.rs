//! Ghost state and in-body proof assertions: `prove!`, `Ghost<T>` and
//! `ghost!`. See the "Ghost state and `prove!`" section of the crate docs.

#[cfg(feature = "assertion-policy-ignore")]
use core::marker::PhantomData;

/// Asserts a condition inside a function body, as Ada's `pragma Assert`.
///
/// `prove!(cond)` and `prove!(cond, "message")` panic like the other
/// contracts when `cond` is false. With the `assertion-policy-ignore`
/// feature the condition is type-checked but never evaluated. Under
/// `cfg(kani)` it becomes `kani::assert`, so Kani proves it for every input.
///
/// The message may be any string literal; it is appended to the panic text.
#[cfg(not(feature = "assertion-policy-ignore"))]
#[macro_export]
macro_rules! prove {
    ($cond:expr $(,)?) => {
        $crate::prove!($cond, "")
    };
    ($cond:expr, $msg:literal $(,)?) => {{
        // `cfg(kani)` is a global cfg, so testing it in the user's crate
        // is correct here (unlike a cargo feature of adars).
        #[cfg(kani)]
        ::kani::assert(
            $cond,
            ::core::concat!("assertion failed: ", ::core::stringify!($cond), " ", $msg),
        );
        #[cfg(not(kani))]
        if !($cond) {
            let msg: &str = $msg;
            if msg.is_empty() {
                ::core::panic!(
                    "assertion failed in `{}`: {}",
                    ::core::module_path!(),
                    ::core::stringify!($cond)
                );
            } else {
                ::core::panic!(
                    "assertion failed in `{}`: {} ({})",
                    ::core::module_path!(),
                    ::core::stringify!($cond),
                    msg
                );
            }
        }
    }};
}

/// Asserts a condition inside a function body (compiled out here by
/// `assertion-policy-ignore`; the condition is type-checked, not evaluated).
#[cfg(feature = "assertion-policy-ignore")]
#[macro_export]
macro_rules! prove {
    ($cond:expr $(,)?) => {
        $crate::prove!($cond, "")
    };
    ($cond:expr, $msg:literal $(,)?) => {{
        let _ = $msg;
        let _ = || -> bool { $cond };
    }};
}

/// Runs statements only when contracts are on: ghost updates and proof
/// scaffolding. Under `assertion-policy-ignore` the block is discarded
/// without being type-checked, so it may freely read [`Ghost::get`].
#[cfg(not(feature = "assertion-policy-ignore"))]
#[macro_export]
macro_rules! ghost {
    ($($body:tt)*) => {{ $($body)* }};
}

/// Runs statements only when contracts are on (discarded here).
#[cfg(feature = "assertion-policy-ignore")]
#[macro_export]
macro_rules! ghost {
    ($($body:tt)*) => {{}};
}

/// A value that exists only for proofs and contracts.
///
/// With contracts on, `Ghost<T>` holds a `T`. Under
/// `assertion-policy-ignore` it is zero-sized and holds nothing, as Ada
/// ghost code vanishes under the same `Assertion_Policy`.
///
/// Writes ([`new`](Self::new), [`from_fn`](Self::from_fn),
/// [`set`](Self::set), [`update`](Self::update)) exist in both modes and do
/// nothing when ignored. Reads ([`get`](Self::get),
/// [`into_inner`](Self::into_inner)) exist **only when contracts are on**:
/// Ada's rule that ghost entities may be used only in ghost code. Read
/// them in `#[pre]`, `#[post]`, `#[invariant]`, [`prove!`] or [`ghost!`],
/// all of which vanish together with the reads. Real code that reads a
/// ghost stops compiling under the ignore policy, which is the point; but
/// Cargo unifies features, so one dependency enabling the policy affects
/// the whole build.
///
/// Prefer [`from_fn`](Self::from_fn) to build one: `new` evaluates its
/// argument even when ignored.
pub struct Ghost<T> {
    #[cfg(not(feature = "assertion-policy-ignore"))]
    value: T,
    #[cfg(feature = "assertion-policy-ignore")]
    value: PhantomData<T>,
}

#[cfg(not(feature = "assertion-policy-ignore"))]
impl<T> Ghost<T> {
    /// Wraps a value.
    #[must_use]
    pub fn new(value: T) -> Self {
        Ghost { value }
    }
    /// Builds the value with `f`; `f` is not called under
    /// `assertion-policy-ignore`.
    #[must_use]
    pub fn from_fn(f: impl FnOnce() -> T) -> Self {
        Ghost { value: f() }
    }
    /// Reads the value. Unavailable under `assertion-policy-ignore`.
    #[must_use]
    pub const fn get(&self) -> &T {
        &self.value
    }
    /// Takes the value out. Unavailable under `assertion-policy-ignore`.
    #[must_use]
    pub fn into_inner(self) -> T {
        self.value
    }
    /// Replaces the value.
    pub fn set(&mut self, value: T) {
        self.value = value;
    }
    /// Updates the value in place; `f` is not called under
    /// `assertion-policy-ignore`.
    pub fn update(&mut self, f: impl FnOnce(&mut T)) {
        f(&mut self.value);
    }
}

#[cfg(feature = "assertion-policy-ignore")]
impl<T> Ghost<T> {
    /// Drops the value: a ghost holds nothing under the ignore policy.
    #[must_use]
    pub fn new(value: T) -> Self {
        drop(value);
        Ghost { value: PhantomData }
    }
    /// Does not call `f`.
    #[must_use]
    pub fn from_fn(_f: impl FnOnce() -> T) -> Self {
        Ghost { value: PhantomData }
    }
    /// Does nothing.
    pub fn set(&mut self, value: T) {
        drop(value);
    }
    /// Does nothing; `f` is not called.
    pub fn update(&mut self, _f: impl FnOnce(&mut T)) {}
}

#[allow(clippy::clone_on_copy)]
impl<T: Clone> Clone for Ghost<T> {
    fn clone(&self) -> Self {
        Ghost {
            value: self.value.clone(),
        }
    }
}
impl<T: Copy> Copy for Ghost<T> {}

impl<T: PartialEq> PartialEq for Ghost<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}
impl<T: Eq> Eq for Ghost<T> {}

impl<T: core::hash::Hash> core::hash::Hash for Ghost<T> {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.value.hash(state);
    }
}

#[cfg(not(feature = "assertion-policy-ignore"))]
impl<T: Default> Default for Ghost<T> {
    fn default() -> Self {
        Ghost {
            value: T::default(),
        }
    }
}
#[cfg(feature = "assertion-policy-ignore")]
impl<T: Default> Default for Ghost<T> {
    fn default() -> Self {
        Ghost { value: PhantomData }
    }
}

#[cfg(not(feature = "assertion-policy-ignore"))]
impl<T: core::fmt::Debug> core::fmt::Debug for Ghost<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Ghost").field(&self.value).finish()
    }
}
#[cfg(feature = "assertion-policy-ignore")]
impl<T: core::fmt::Debug> core::fmt::Debug for Ghost<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Ghost(..)")
    }
}

#[cfg(all(kani, feature = "kani"))]
impl<T: kani::Arbitrary> kani::Arbitrary for Ghost<T> {
    fn any() -> Self {
        #[cfg(not(feature = "assertion-policy-ignore"))]
        {
            Ghost { value: kani::any() }
        }
        #[cfg(feature = "assertion-policy-ignore")]
        {
            Ghost { value: PhantomData }
        }
    }
}
