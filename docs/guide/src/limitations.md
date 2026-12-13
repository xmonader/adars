# Limitations and design notes

## Choices

- **Ranged arithmetic returns the base type.** `a + b` on two
  `RangedU8<0, 100>` is a `u8`; the range is checked when the value goes
  back into a ranged type, as in Ada. Distinct ranged types use closed
  arithmetic instead and panic at the caller's line on overflow.
- **Ranged types have no `Default`.** Zero may be outside the range, and Ada
  does not invent initial values for scalars. Modular and decimal types
  default to zero, which is always valid.
- **Invalid type parameters are compile errors.** `ModU8<0>`,
  `ModU8<1000>`, `Decimal<25, 2>` fail wherever they are used, including
  `lit`, `Default` and constants.
- **Contracts panic.** A broken contract is a bug, not an error to handle,
  so it panics with the function name and the condition's text. Compile
  them out with `assertion-policy-ignore`.

## Contracts

- `#[invariant]` is checked on exit from `pub` methods that borrow `self`
  and on `pub` functions returning `Self`, `Option<Self>` or
  `Result<Self, E>`. Private helpers may break it in between. `pub(crate)`
  counts as public.
- Methods returning a mutable borrow of `self` are not checked. When such a
  return type hides its lifetime (`-> Guard`), the build fails with E0501;
  mark the method `#[skip_invariant]`.
- On an `async fn`, `#[pre]` and the `old(..)` captures run when the
  future is first polled, `#[post]` when the body finishes.
  `#[post]` is not supported on `const` functions.
- Under Kani, a mutating method needs `kani::modifies(self)` after the adars
  attributes, and a postcondition result that is not only projected
  (`result.x`) must be `Clone`.

## Tasking

- Tasking is for OS threads, as Ada tasks are. `Protected` waits,
  `Entry::call`, `Select` and `Periodic` block the thread they run on. In
  async code (tokio, async-std, smol) that thread is an executor worker:
  blocking it stalls every task scheduled there. Use them on threads you
  spawn yourself (`std::thread::spawn`, or tokio's `spawn_blocking` for a
  short wait), and use the runtime's own channels, locks and intervals
  inside async tasks. `Protected::function`, `procedure` and
  `try_entry` never wait: they only take a lock briefly and are fine
  anywhere a `std::sync::Mutex` is.
- A task's `Hub` belongs to the server thread. Dropping it terminates the
  task: callers get `CallError::Terminated`, and a `Select` still waiting on
  its entries panics (`Tasking_Error`).
- A guard is evaluated once per `select`, as in Ada. A closed guard with no
  `or_else` or delay waits for the other alternatives only.
- A panic in an accept body propagates to both the server and the caller.
  A panic in a protected operation poisons the object, and later operations
  panic too.

## Semantic versioning

Every `#[doc(hidden)]` item (`__private`, the `__kani_*` attributes,
`layout::__mask`) exists for macro expansions and is exempt from semantic
versioning. Error enums, `Selected` and `Tick` are `#[non_exhaustive]`.
