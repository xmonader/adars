# Ada to adars

If you read Ada, this is where each idea went.

| Ada | adars |
|-----|-------|
| `type Percent is range 0 .. 100;` | `type Percent = RangedU8<0, 100>;` |
| `subtype Small is Percent range 0 .. 10;` | `Percent::convert::<0, 10>()` between ranged types |
| `type Hour is mod 24;` | `type Hour = ModU8<24>;` |
| `type Money is delta 0.01 digits 12;` | `type Money = Decimal<12, 2>;` |
| `type Meters is new Float;` | `distinct! { type Meters is new ..; }` |
| `T'First`, `T'Last`, `'Succ`, `'Pred`, `'Pos`, `'Val`, `'Range` | the `Discrete` trait |
| `array (Day) of Hours` | `DArray<Day, Hours, 7>` |
| `array (Row, Col) of Cell` | `DArray<(Row, Col), Cell, N>` |
| `with Dynamic_Predicate => ...` | `subtype! { ... where \|v\| ... }` |
| `for R use record ... at 0 range ..` | `#[layout(u16)]` with `#[bits(lo..=hi)]` |
| `for Color use (Red => 1, ...)` | `#[derive(BitField)]` with `Red = 1` |
| `X'Valid` | `from_bits` checks every field |
| `with Pre`, `Post`, `X'Old`, `F'Result` | `#[pre(..)]`, `#[post(..)]`, `old(..)`, `result` |
| `with Type_Invariant` | `#[invariant(..)]` on an `impl` block |
| `pragma Assertion_Policy (Ignore)` | the `assertion-policy-ignore` feature |
| SPARK proof of contracts | the `kani` feature and `#[kani::proof_for_contract]` |
| `Constraint_Error` | `RangeError`, or a panic from closed arithmetic |
| `protected` with `entry ... when ...` | `Protected<T>` with `entry(barrier, body)` |
| task entries, `accept` | `Hub`, `Entry::call`, `Entry::accept` |
| `select ... or ... else` / `or delay` | `Select` with `when`, `or_else`, `or_delay` |
| conditional and timed entry calls | `Entry::try_call`, `Entry::call_timeout` |
| `Tasking_Error` | `CallError::Terminated` |
| `delay until Next` | `Periodic`, `delay_until` |
