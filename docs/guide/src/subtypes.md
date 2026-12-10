# Subtypes with predicates

Some values are a plain type plus a rule: a `String` that is not empty, a
`Vec` that is sorted, a `Day` that is a weekend day. This chapter covers
`subtype!`, which declares such a type so that the rule is checked once,
where the value is created, and can never be skipped afterwards.

## The problem: a validated string that can be built unvalidated

Here is the usual Rust answer, a newtype with a validating constructor:

```rust
pub struct Username(pub String);

impl Username {
    pub fn new(s: &str) -> Result<Username, String> {
        if s.len() >= 3 && s.chars().all(|c| c.is_ascii_alphanumeric()) {
            Ok(Username(s.to_string()))
        } else {
            Err(format!("bad username {s:?}"))
        }
    }
}

fn welcome(u: &Username) -> String {
    format!("welcome, {}", u.0)
}

// Months later, in a handler written in a hurry:
let u = Username(String::new());
assert_eq!(welcome(&u), "welcome, ");
```

The type says "this is a valid username", and the empty string walks
straight through. The `pub` on the field is the usual cause: it was made
public for convenience, or for a test, and from then on any code can build
one without the check. Even with a private field, the rule lives in one
function you wrote by hand, along with the `Deref`, `AsRef`, `TryFrom`
and `Into` impls that the rest of the code wants. People skip the impls and
reach for `.0`, which is how the field becomes public.

A second form of the same bug is a rule that nobody encoded in a type at
all. A function says in a comment that its argument "must be sorted" and
does a binary search on whatever it is given.

## The Ada idea

Ada has *subtypes*: a subtype is a base type together with a constraint.
`subtype Weekend is Day with Static_Predicate => Weekend in Sat | Sun;`
declares `Weekend` as the days of `Day` that satisfy the predicate. A
`Static_Predicate` is a restricted condition the compiler can analyse, for
example a set of enumeration values. A `Dynamic_Predicate` is any boolean
expression, such as "the list is sorted". When a value is converted to the
subtype, the predicate is evaluated and a failure raises an exception
(`Assertion_Error`) instead of letting the value through.

`adars` has one form, `subtype!`, which behaves like a dynamic predicate:
an arbitrary expression evaluated when you build the value. The Rust twist
is that the result is a distinct newtype with a private field, so the
check cannot be bypassed by assignment. Ada's subtype is interchangeable
with its base (the check happens on assignment); ours is a separate type
you convert to and from explicitly.

## Basics

```rust
use adars::subtype;

subtype! {
    #[derive(Debug)]
    pub subtype NonEmpty is String where |s| !s.is_empty();
}

let name = NonEmpty::new("Ada".to_string()).unwrap();
assert_eq!(name.len(), 3);           // Deref to String
assert_eq!(name.to_uppercase(), "ADA");

let err = NonEmpty::new(String::new()).unwrap_err();
assert_eq!(err.subtype, "NonEmpty");
assert_eq!(err.value, "");           // you get the rejected value back
assert_eq!(err.to_string(), "\"\" fails the predicate of subtype NonEmpty");
```

The declaration has the form

```text
subtype! {
    $(#[attrs])*
    $vis subtype Name is BaseType where |v| predicate_expression;
    ...
}
```

`v` is bound to `&BaseType` and the expression must evaluate to `bool`.
You can declare several subtypes in one invocation, each with its own
attributes, doc comments and visibility.

## The generated API

For each declaration you get a tuple struct `Name(Base)` with a private
field, plus:

| Item | Signature | Purpose |
|------|-----------|---------|
| `Name::predicate` | `fn(&Base) -> bool` | the rule, usable on its own |
| `Name::new` | `fn(Base) -> Result<Name, PredicateError<Base>>` | the only way in |
| `Name::into_inner` | `fn(self) -> Base` | take the base value out |
| `Deref` | `Target = Base` | read access to the base, with all its methods |
| `AsRef<Base>` | `fn as_ref(&self) -> &Base` | for APIs taking `AsRef` |
| `TryFrom<Base>` | `Error = PredicateError<Base>` | `Name::try_from(x)` and `x.try_into()` |
| `From<Name> for Base` | | `let b: Base = name.into()` |

There is no `DerefMut`, so you cannot get at the base mutably and break the
rule behind the type's back. There is also no `Default`, `Clone`, `Debug`,
`PartialEq` or anything else unless you ask: put `#[derive(..)]` in the
attributes. This is deliberate, because derives for a validated type are
yours to decide.

```rust
use adars::subtype;

subtype! {
    /// A message that is not empty.
    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    pub subtype Message is String where |s| !s.trim().is_empty();
}

let m = Message::new("hello".to_string()).unwrap();
let copy = m.clone();
assert_eq!(m, copy);
println!("{m:?}"); // Message("hello")
```

### Checking without building

`predicate` is an associated function on the subtype, so you can test a
base value without constructing anything, for example to give an early
error in a form:

```rust
use adars::subtype;

subtype! {
    pub subtype Port is u16 where |p| *p >= 1024;
}

assert!(Port::predicate(&8080));
assert!(!Port::predicate(&80));
```

### Converting

`new`, `TryFrom` and `try_into` all run the predicate. Going back out is
unchecked, since it cannot break anything:

```rust
use adars::subtype;

subtype! {
    #[derive(Debug)]
    pub subtype Port is u16 where |p| *p >= 1024;
}

let p = Port::new(8080).unwrap();
let n: u16 = p.into();                 // From<Port> for u16
assert_eq!(n, 8080);

let q: Result<Port, _> = 80u16.try_into(); // TryFrom<u16>
assert!(q.is_err());

let r = Port::try_from(9000).unwrap();
assert_eq!(*r.as_ref(), 9000);
assert_eq!(r.into_inner(), 9000);
```

### Reading through `Deref`

The base type's `&self` methods are available directly. You never have to
call `into_inner` just to read:

```rust
use adars::subtype;

subtype! {
    pub subtype Sorted is Vec<i32> where |v| v.windows(2).all(|w| w[0] <= w[1]);
}

let s = Sorted::new(vec![1, 3, 5, 9]).unwrap();
assert_eq!(s.len(), 4);
assert_eq!(s.first(), Some(&1));
assert_eq!(s.binary_search(&5), Ok(2)); // sound: it really is sorted
assert_eq!(s.iter().sum::<i32>(), 18);
```

Changing the value means passing through the predicate again:

```rust
use adars::subtype;

subtype! {
    #[derive(Debug)]
    pub subtype Sorted is Vec<i32> where |v| v.windows(2).all(|w| w[0] <= w[1]);
}

let s = Sorted::new(vec![1, 3, 9]).unwrap();

let mut v = s.into_inner();
v.push(5);
assert!(Sorted::new(v.clone()).is_err()); // 9, 5 is out of order
v.sort();
let s = Sorted::new(v).unwrap();
assert_eq!(*s, [1, 3, 5, 9]);
```

### Errors

`PredicateError<T>` has two public fields: `value: T`, the rejected value,
and `subtype: &'static str`, the subtype's name. It implements `Debug`
and `Display` (when `T: Debug`), `Clone` and `PartialEq` (when `T` does),
and `core::error::Error`, so it works with `?` and `Box<dyn Error>`.

```rust
use adars::subtype;
use std::error::Error;

subtype! {
    #[derive(Debug)]
    pub subtype NonEmpty is String where |s| !s.is_empty();
}

fn read(input: &str) -> Result<NonEmpty, Box<dyn Error>> {
    Ok(NonEmpty::new(input.to_string())?)
}

assert!(read("x").is_ok());
let e = read("").unwrap_err();
assert_eq!(e.to_string(), "\"\" fails the predicate of subtype NonEmpty");
```

Because the error returns the value, you can recover without cloning
first. A rejected `Vec` hands its allocation back for repair:

```rust
use adars::subtype;

subtype! {
    pub subtype Sorted is Vec<i32> where |v| v.windows(2).all(|w| w[0] <= w[1]);
}

let input = vec![3, 1, 2];
let sorted = match Sorted::new(input) {
    Ok(s) => s,
    Err(e) => {
        let mut v = e.value;
        v.sort();
        Sorted::new(v).unwrap()
    }
};
assert_eq!(*sorted, [1, 2, 3]);
```

## Choosing the base type

The base can be any type: an enum, a primitive, a `String`, a collection,
or one of the adars types such as a [ranged integer](ranged.md). Layering a
predicate on a ranged base is the way to say "an integer in 0..=100 that is
also even": the range goes in the type, the extra rule in the predicate.

```rust
use adars::{subtype, RangedU8};

subtype! {
    #[derive(Clone, Copy, Debug)]
    pub subtype EvenPercent is RangedU8<0, 100> where |p| p.get() % 2 == 0;
}

let p = EvenPercent::new(RangedU8::lit::<42>()).unwrap();
assert_eq!(p.get(), 42);                 // a RangedU8 method, via Deref
assert!(EvenPercent::new(RangedU8::lit::<7>()).is_err());
```

For an enum base, this is the Ada `Static_Predicate` case:

```rust
use adars::subtype;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

subtype! {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub subtype Weekend is Day where |d| matches!(d, Day::Sat | Day::Sun);
}

assert!(Weekend::new(Day::Sun).is_ok());
let err = Weekend::new(Day::Mon).unwrap_err();
assert_eq!(err.value, Day::Mon);
assert_eq!(err.to_string(), "Mon fails the predicate of subtype Weekend");
```

If the rule is only "a contiguous run of values", you may not need a
subtype at all: a [ranged integer](ranged.md) states a range in its type,
and [`Discrete`](discrete.md) gives you `Day::Sat.to(Day::Sun)` for
iteration and membership tests. Use `subtype!` for the rules a range
cannot express: sets with holes, string formats, sortedness, relations
between fields.

## What is checked when

### While compiling

- A value of the subtype cannot be made by any path other than `new`,
  `try_from`, or `try_into`, as long as the struct is declared in a module
  of its own (see the next section). Trying to use the constructor, or to
  mutate through `Deref`, is a compile error:

```rust,compile_fail
mod accounts {
    adars::subtype! {
        #[derive(Debug)]
        pub subtype Username is String where |s| !s.is_empty();
    }
}
let u = accounts::Username(String::new());
```

```text
error[E0603]: tuple struct constructor `Username` is private
```

```rust,compile_fail
adars::subtype! {
    #[derive(Debug)]
    pub subtype Username is String where |s| !s.is_empty();
}
let u = Username::new("ada".into()).unwrap();
u.push_str("x");
```

```text
error[E0596]: cannot borrow data in dereference of `Username` as mutable
```

- A plain base value does not pass for the subtype. A function taking
  `&Username` rejects a `&String`:

```rust,compile_fail
adars::subtype! {
    pub subtype Username is String where |s| !s.is_empty();
}
fn greet(_u: &Username) {}
greet(&String::from("x"));
```

```text
error[E0308]: mismatched types: expected `&Username`, found `&String`
```

  This is the property that makes the subtype worth having: validation
  moves to the boundary, and everything inside takes the stronger type.

### While running

- `new` evaluates your predicate once and returns `Err(PredicateError)`
  when it is false. Nothing panics, unless your predicate does.
- The error carries the rejected value and the subtype's name, and its
  `Display` text is `<value:?> fails the predicate of subtype <Name>`.
- The predicate costs what you wrote: `!s.is_empty()` is free, the sortedness
  check above is linear in the length. It runs on every `new`, never on
  reads.

### Never

The predicate is never re-evaluated after construction. That is sound for
plain data, because the only access is shared (`Deref`, `AsRef`) and
`into_inner` hands the value away along with the guarantee. It is not
sound if the base has interior mutability; see the pitfalls.

## Keeping the field private

The struct is generated with a private tuple field, and Rust privacy is by
module. The field is private to the module that contains the `subtype!`
invocation, so code in that same module could write
`Username(String::new())`. To make the check unavoidable, put the invocation
in a small module of its own and re-export the type:

```rust
mod username {
    use adars::subtype;

    subtype! {
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub subtype Username is String where |s| {
            (3..=16).contains(&s.len())
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        };
    }
}
use username::Username;

assert!(Username::new("ada_l".to_string()).is_ok());
assert!(Username::new("7up".to_string()).is_err());
assert!(Username::new("ab".to_string()).is_err());
```

The predicate can be a block, as above, or call a function. Everything
outside `mod username` can only use `new` and friends.

## Patterns

### Validate at the edge, trust inside

Parse input into subtypes once, at the boundary. Functions further in take
the subtype and need no checks:

```rust
mod types {
    use adars::subtype;

    subtype! {
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub subtype Email is String where |s| is_email(s);

        #[derive(Clone, Debug)]
        pub subtype NonEmptyList is Vec<Email> where |v| !v.is_empty();
    }

    fn is_email(s: &str) -> bool {
        match s.split_once('@') {
            Some((local, domain)) => {
                !local.is_empty()
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
                    && domain.contains('.')
                    && !s.contains(char::is_whitespace)
                    && domain.matches('@').count() == 0
            }
            None => false,
        }
    }
}
use types::{Email, NonEmptyList};

/// Cannot be called with an empty recipient list or an unchecked address.
fn send(to: &NonEmptyList, subject: &str) -> String {
    let first = to.first().unwrap(); // sound: the list is never empty
    format!("{subject} -> {} (+{} more)", &**first, to.len() - 1)
}

fn parse_recipients(raw: &[&str]) -> Result<NonEmptyList, Box<dyn std::error::Error>> {
    let mut v = Vec::new();
    for r in raw {
        v.push(Email::new(r.to_string())?);
    }
    Ok(NonEmptyList::new(v)?)
}

let to = parse_recipients(&["ada@example.org", "grace@example.org"]).unwrap();
assert_eq!(send(&to, "hi"), "hi -> ada@example.org (+1 more)");

assert!(parse_recipients(&[]).is_err());                  // empty list
assert!(parse_recipients(&["ada@example"]).is_err());     // no dot in domain
```

`NonEmptyList` shows why `Deref` matters: `to.first().unwrap()` appears
safe in the reader's eyes because the type guarantees at least one element.
Compare that with a `Vec` plus a comment. Note the double deref in the
example: `first` is `&Email`, and `&**first` is the `&str` inside it, going
through `Email` then `String`.

The `is_email` here is deliberately simple. Real address validation is a
rabbit hole; the point is where the check lives, not its rules.

### A rule between several values

A predicate can look at the whole value, which is how you encode a
relation the fields of a struct must satisfy:

```rust
use adars::subtype;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval { pub lo: i32, pub hi: i32 }

subtype! {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub subtype ValidInterval is Interval where |i| i.lo <= i.hi;
}

fn length(i: ValidInterval) -> i32 {
    i.hi - i.lo // never negative
}

assert_eq!(length(ValidInterval::new(Interval { lo: 2, hi: 9 }).unwrap()), 7);
assert!(ValidInterval::new(Interval { lo: 9, hi: 2 }).is_err());
```

A reader of `length` sees `ValidInterval` and knows the subtraction is
nonnegative; the one place that checks it is `new`. If the struct itself
should not be constructible with `lo > hi` at all, the stronger move is to
make its fields private and give it a constructor. A subtype is the cheap
option when the base type is not yours or the rule is a property of just a
few functions' arguments.

### Several rules on one base

Stack subtypes by using one as the base of the next. Each layer has its
own name in the error:

```rust
use adars::subtype;

subtype! {
    #[derive(Clone, Debug)]
    pub subtype Ascii is String where |s| s.is_ascii();
}

subtype! {
    #[derive(Debug)]
    pub subtype ShortAscii is Ascii where |a| a.len() <= 8;
}

let a = Ascii::new("hello".into()).unwrap();
let s = ShortAscii::new(a).unwrap();
assert_eq!(s.len(), 5); // Deref: ShortAscii -> Ascii -> String -> str

let long = Ascii::new("much too long".into()).unwrap();
assert_eq!(ShortAscii::new(long).unwrap_err().subtype, "ShortAscii");
assert_eq!(Ascii::new("café".into()).unwrap_err().subtype, "Ascii");
```

`Ascii` and `ShortAscii` derive `Debug` here because `Result::unwrap_err`
requires the `Ok` type to be `Debug`. `unwrap` needs only the error to be
`Debug`, which `PredicateError<T>` is whenever `T` is.

## Pitfalls and limits

- **Not a generic type.** `subtype!` names a concrete base: `Vec<Email>`
  is fine, `NonEmptyList<T>` is not expressible. For a generic wrapper,
  write the newtype by hand.
- **Interior mutability breaks the guarantee.** If the base contains a
  `Cell`, `RefCell`, `Mutex` or atomics, `Deref` lets callers change the
  value through `&self` and the predicate is not re-run. Use plain data as
  the base.
- **The predicate does not see later changes.** There is no `DerefMut`,
  so you change a subtype value by `into_inner`, edit, then `new` again.
  That re-check is the intended cost.
- **Not `const`.** `new` is an ordinary function. You cannot build
  subtype values in a `const` or `static` (use `LazyLock`, or a ranged type
  for numeric bounds checked at compile time).
- **No automatic arithmetic or comparison.** Derive `PartialEq`, `Ord`,
  `Hash`, `Clone` and `Copy` yourself, and only where they preserve the rule.
  Deriving `Default` on a subtype whose predicate rejects the default
  makes a way to build an invalid value.
- **The field is module-private, not private to the macro.** Put the
  invocation in its own module, as shown, if you want the guarantee against
  other code in the same module.
- **Errors say which subtype, not which rule.** `PredicateError` has no
  message field. If you want "username must start with a letter", test
  the pieces before calling `new`, or write a small error enum around it.
- **Not Ada's assignment check.** In Ada the predicate also guards
  assignments to variables of the subtype. Here the guard is the
  constructor, and that is all you need, since the type is distinct.

## Compared with other approaches

A hand-written newtype with a private field and a `TryFrom` impl is the
same design. `subtype!` saves you the boilerplate (`Deref`, `AsRef`,
`TryFrom`, `From`, `into_inner`, an error type that returns the value) and
puts the rule in one visible place. If you need a custom error type, extra
inherent methods or generics, the hand-written newtype is the right tool
and costs a few dozen lines.

`nutype` is a crate for the same job through an attribute macro: you list
sanitizers and validators (trim, lowercase, `len_char_min`, `regex`...)
and get a newtype with its own generated error enum. It is richer than
`subtype!` where a rule is a standard one. The adars macro takes an
arbitrary Rust expression instead, with no built-in sanitizers.

`validator` takes a different approach: you validate a struct that already
exists, usually at the deserialization boundary, by running its rules. The
result is the same struct, so later code cannot tell checked values from
unchecked ones. A subtype type makes the checked state visible in
signatures.

## Cheat sheet

| Ada | adars | Notes |
|-----|-------|-------|
| `subtype S is T with Dynamic_Predicate => P` | `subtype! { pub subtype S is T where \|v\| P; }` | `v: &T` |
| `subtype S is T with Static_Predicate => X in A \| B` | `where \|v\| matches!(v, A \| B)` | same macro |
| `S (X)` conversion, check | `S::new(x)` / `S::try_from(x)` | `Result<S, PredicateError<T>>` |
| `X in S` membership test | `S::predicate(&x)` | no value built |
| `T (S_Value)` | `s.into()` / `s.into_inner()` | unchecked, cannot fail |
| read `S_Value` as `T` | `*s`, `s.as_ref()`, methods via `Deref` | read only |
| exception on failure | `Err(PredicateError { value, subtype })` | no panic |
| extra traits | `#[derive(..)]` in the attributes | none by default |
