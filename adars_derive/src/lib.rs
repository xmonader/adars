//! Derive macros for [`adars`](https://docs.rs/adars).
//!
//! Written against `proc_macro` alone, so the crate has no dependencies.

use proc_macro::{Delimiter, TokenStream, TokenTree};

mod contracts;
mod layout;
mod loops;
mod pretty;
mod quote;
mod totality;

/// Precondition: Ada's `with Pre => Cond`. Checked when the function is
/// entered, before its body runs.
///
/// `#[pre(cond)]` or `#[pre(cond, "message")]`; stack several. A failed check
/// panics with the function name and the condition's text.
#[proc_macro_attribute]
pub fn pre(args: TokenStream, item: TokenStream) -> TokenStream {
    contracts::expand_fn(contracts::Kind::Pre, args, item).unwrap_or_else(|e| quote::error(&e))
}

/// Postcondition: Ada's `with Post => Cond`. Checked when the function
/// returns, including early `return` and `?`.
///
/// Inside the condition, `result` is the return value and `old(expr)` is
/// `expr` cloned on entry (Ada's `X'Old`).
#[proc_macro_attribute]
pub fn post(args: TokenStream, item: TokenStream) -> TokenStream {
    contracts::expand_fn(contracts::Kind::Post, args, item).unwrap_or_else(|e| quote::error(&e))
}

/// Type invariant: Ada's `with Type_Invariant => Cond`, placed on an inherent
/// `impl` block. The condition uses `self`.
///
/// It is checked on exit from every `pub` method that borrows `self` (except
/// those returning `&mut`, which keep `self` borrowed) and on the result of
/// every `pub` function returning `Self`. Private helpers may break it in
/// between, as in Ada.
#[proc_macro_attribute]
pub fn invariant(args: TokenStream, item: TokenStream) -> TokenStream {
    contracts::expand_invariant(args, item).unwrap_or_else(|e| quote::error(&e))
}

/// Promise that the function never panics, and have Kani prove it.
///
/// Without the `kani` feature the function is left untouched: the promise is
/// documentation. With it, a `#[kani::proof]` harness named
/// `__adars_never_panics_<fn>` is generated under `cfg(kani)`; see the
/// README. Options: `assoc` (an associated function without a receiver),
/// `manual` (promise only; no harness).
#[proc_macro_attribute]
pub fn never_panics(args: TokenStream, item: TokenStream) -> TokenStream {
    totality::expand(totality::Promise::NeverPanics, args, item)
        .unwrap_or_else(|e| quote::error(&e))
}

/// Promise that the function never panics and always terminates, and have
/// Kani prove both within its unwind bound.
///
/// Like [`never_panics`], with the harness `__adars_total_<fn>` and the
/// option `unwind = N`, which becomes `#[kani::unwind(N)]`. Termination is
/// proved only within that bound.
#[proc_macro_attribute]
pub fn total(args: TokenStream, item: TokenStream) -> TokenStream {
    totality::expand(totality::Promise::Total, args, item).unwrap_or_else(|e| quote::error(&e))
}

/// Opt a `pub` method out of the `#[invariant]` check on its impl block,
/// for example one whose result borrows `self` mutably in a way the macro
/// cannot see. Outside an `#[invariant]` block it does nothing.
#[proc_macro_attribute]
pub fn skip_invariant(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Loop invariant: Ada's `pragma Loop_Invariant`. A statement inside a loop
/// body, checked each time it is reached.
///
/// `loop_invariant!(cond)` or `loop_invariant!(cond, "message")`. A failed
/// check panics with the condition's text and the function's name when the
/// enclosing function has `#[loops]`, the module's otherwise. Compiled to
/// nothing under
/// `assertion-policy-ignore`.
#[proc_macro]
pub fn loop_invariant(input: TokenStream) -> TokenStream {
    loops::invariant_check(input, None).unwrap_or_else(|e| quote::error(&e))
}

/// Loop variant: Ada's `pragma Loop_Variant`. Only valid inside a function
/// marked `#[loops]`, which rewrites it; anywhere else it is a compile error.
///
/// `loop_variant!(decreases EXPR)` or `loop_variant!(increases EXPR)`, with an
/// optional `, "message"`.
#[proc_macro]
pub fn loop_variant(_input: TokenStream) -> TokenStream {
    loops::variant_without_attribute()
}

/// Enables `loop_variant!` (and names the function in `loop_invariant!`
/// failures) in the loops of the function it is attached to.
///
/// Each `loop_variant!(decreases m)` / `(increases m)` statement checks that
/// the measure `m` moved strictly since the previous time the statement was
/// reached in the same loop; the first time it only records. The measure
/// needs `PartialOrd + Clone`. Nested loops work, and `break`/`continue`
/// need nothing special.
#[proc_macro_attribute]
pub fn loops(args: TokenStream, item: TokenStream) -> TokenStream {
    loops::expand(args, item).unwrap_or_else(|e| quote::error(&e))
}

/// Internal: an invariant's entry condition for Kani, merged by a sibling
/// `#[pre]`/`#[post]`. Expands to nothing on its own.
#[doc(hidden)]
#[proc_macro_attribute]
pub fn __kani_requires(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Internal: an invariant's exit condition for Kani, merged by a sibling
/// `#[pre]`/`#[post]`. Expands to nothing on its own.
#[doc(hidden)]
#[proc_macro_attribute]
pub fn __kani_ensures(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Derive `adars::Discrete` for a fieldless enum.
///
/// Positions follow declaration order, like Ada's `'Pos`. The enum must also
/// derive `Copy` and `Ord`. Explicit discriminants (`A = 5`) are rejected: a
/// derived `Ord` orders by discriminant, which could then disagree with the
/// declaration order that `index()` uses.
#[proc_macro_derive(Discrete)]
pub fn derive_discrete(input: TokenStream) -> TokenStream {
    finish(
        parse_enum(input, "Discrete", false).map(|(name, variants)| {
            let count = variants.len();
            let mut to_index = String::new();
            let mut from_index = String::new();
            for (i, v) in variants.iter().enumerate() {
                to_index.push_str(&format!("{name}::{v} => {i}usize,"));
                from_index.push_str(&format!(
                    "{i}usize => ::core::option::Option::Some({name}::{v}),"
                ));
            }
            format!(
                "#[automatically_derived]
            impl ::adars::Discrete for {name} {{
                const COUNT: usize = {count}usize;
                #[inline]
                fn index(self) -> usize {{
                    match self {{ {to_index} }}
                }}
                #[inline]
                fn from_index(index: usize) -> ::core::option::Option<Self> {{
                    match index {{ {from_index} _ => ::core::option::Option::None }}
                }}
            }}"
            )
        }),
    )
}

/// Derive `adars::BitField` for a fieldless enum: Ada's enumeration
/// representation clause.
///
/// Each variant is stored as its discriminant, so `enum Cmd { Read = 0x1,
/// Write = 0x4 }` gives the codes 1 and 4, and decoding any other code fails
/// the validity check. The field width is what the codes need: unsigned when
/// none is negative, otherwise two's complement. The enum must be `Copy`.
#[proc_macro_derive(BitField)]
pub fn derive_bitfield(input: TokenStream) -> TokenStream {
    finish(parse_enum(input, "BitField", true).map(|(name, variants)| {
        let codes: Vec<String> = variants
            .iter()
            .map(|v| format!("{name}::{v} as i128"))
            .collect();
        let arms: String = variants
            .iter()
            .map(|v| {
                format!(
                    "r if r == ::adars::layout::enum_raw({name}::{v} as i128, Self::BITS) => ::core::option::Option::Some({name}::{v}),"
                )
            })
            .collect();
        format!(
            "#[automatically_derived]
            impl ::adars::BitField for {name} {{
                const BITS: u32 = ::adars::layout::enum_bits(&[{codes}]);
                #[inline]
                fn to_raw(self) -> u64 {{
                    ::adars::layout::enum_raw(self as i128, Self::BITS)
                }}
                #[inline]
                fn from_raw(raw: u64) -> ::core::option::Option<Self> {{
                    match raw {{ {arms} _ => ::core::option::Option::None }}
                }}
            }}",
            codes = codes.join(", ")
        )
    }))
}

/// Representation clause for a struct: `#[layout(u16)]`, with a
/// `#[bits(lo..=hi)]` or `#[bits(n)]` on every field.
///
/// Generates `to_bits`, `from_bits` (which validates every field, like Ada's
/// `'Valid`) and little/big-endian byte conversions. Overlapping fields,
/// fields outside the storage word, and fields too narrow for their type
/// are compile errors. Bit 0 is the least significant.
#[proc_macro_attribute]
pub fn layout(args: TokenStream, item: TokenStream) -> TokenStream {
    layout::expand(args, item).unwrap_or_else(|e| quote::error(&e))
}

/// Declare distinct types: `pub type Meters is new Decimal<9, 3>;`.
///
/// Each declaration creates a unique tag, a type alias for
/// `adars::Distinct<Base, Tag>`, and a constructor function named after the
/// type, so `Meters(x)` converts as in Ada. See `adars::Distinct`.
#[proc_macro]
pub fn distinct(input: TokenStream) -> TokenStream {
    expand_distinct(input)
}

fn expand_distinct(input: TokenStream) -> TokenStream {
    match distinct_decls(input) {
        Ok(ts) => ts,
        Err(msg) => quote::error(&msg),
    }
}

fn distinct_decls(input: TokenStream) -> Result<TokenStream, String> {
    use proc_macro::{Ident, Span};
    let mut out = TokenStream::new();
    let mut iter = input.into_iter().peekable();
    while iter.peek().is_some() {
        // `#[cfg]`-like attributes go on every generated item, so a
        // configured-out declaration leaves nothing behind. Others (docs)
        // go on the type alias.
        let mut cfg_attrs = TokenStream::new();
        let mut attrs = TokenStream::new();
        let mut vis = TokenStream::new();
        loop {
            match iter.next() {
                Some(hash @ TokenTree::Punct(_)) if hash.to_string() == "#" => match iter.next() {
                    Some(TokenTree::Group(g)) => {
                        let first = g.stream().into_iter().next().map(|t| t.to_string());
                        let target = match first.as_deref() {
                            Some("cfg") | Some("cfg_attr") => &mut cfg_attrs,
                            _ => &mut attrs,
                        };
                        target.extend([hash, TokenTree::Group(g)]);
                    }
                    _ => return Err("expected an attribute after `#`".into()),
                },
                Some(TokenTree::Ident(id)) if id.to_string() == "type" => break,
                Some(tt) => vis.extend([tt]),
                None => return Err("expected `type Name is new Base;`".into()),
            }
        }
        let name = match iter.next() {
            Some(TokenTree::Ident(id)) => id,
            _ => return Err("expected a type name after `type`".into()),
        };
        let plain = name.to_string().trim_start_matches("r#").to_string();
        for kw in ["is", "new"] {
            match iter.next() {
                Some(TokenTree::Ident(id)) if id.to_string() == kw => {}
                _ => return Err(format!("expected `type {plain} is new Base;`")),
            }
        }
        let mut base = TokenStream::new();
        loop {
            match iter.next() {
                Some(TokenTree::Punct(p)) if p.as_char() == ';' => break,
                Some(tt) => base.extend([tt]),
                None => return Err(format!("missing `;` after the declaration of `{plain}`")),
            }
        }
        if base.is_empty() {
            return Err(format!("`{plain}` needs a base type"));
        }
        let tag = TokenStream::from(TokenTree::Ident(Ident::new(
            &format!("__adars_distinct_{plain}"),
            Span::call_site(),
        )));
        let name = TokenStream::from(TokenTree::Ident(name));
        let name_lit = TokenStream::from(TokenTree::Literal(proc_macro::Literal::string(&plain)));
        let doc = TokenStream::from(TokenTree::Literal(proc_macro::Literal::string(&format!(
            "Convert to the distinct type `{plain}`."
        ))));
        // __S0 cfg attrs, __S1 other attrs, __S2 vis, __S3 name, __S4 base,
        // __S5 tag, __S6 name literal, __S7 constructor doc.
        out.extend(quote::q(
            "__S0 #[doc(hidden)] #[allow(non_camel_case_types)] __S2 enum __S5 {}
            __S0 impl ::adars::DistinctTag for __S5 { const NAME: &'static str = __S6; }
            __S0 __S1 __S2 type __S3 = ::adars::Distinct<__S4, __S5>;
            __S0 #[doc = __S7] #[allow(non_snake_case)] #[inline]
            __S2 const fn __S3(base: __S4) -> __S3 { ::adars::Distinct::new(base) }",
            &[cfg_attrs, attrs, vis, name, base, tag, name_lit, doc],
        ));
    }
    Ok(out)
}

fn finish(code: Result<String, String>) -> TokenStream {
    match code {
        Ok(code) => code.parse().expect("adars_derive generated invalid Rust"),
        Err(msg) => quote::error(&msg),
    }
}

/// The name and variants of a fieldless, non-generic enum.
fn parse_enum(
    input: TokenStream,
    what: &str,
    allow_discriminants: bool,
) -> Result<(String, Vec<String>), String> {
    let mut tokens = input.into_iter();

    // Find `enum <Name>`, skipping attributes and visibility.
    let name = loop {
        match tokens.next() {
            Some(TokenTree::Ident(id)) => match id.to_string().as_str() {
                "enum" => match tokens.next() {
                    Some(TokenTree::Ident(name)) => break name.to_string(),
                    _ => return Err("expected an enum name".into()),
                },
                "struct" | "union" => {
                    return Err(format!("{what} can only be derived for fieldless enums"));
                }
                _ => {}
            },
            Some(_) => {}
            None => return Err("expected an enum".into()),
        }
    };

    let body = match tokens.next() {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => g,
        Some(TokenTree::Punct(p)) if p.as_char() == '<' => {
            return Err(format!("{what} cannot be derived for generic enums"));
        }
        _ => {
            return Err(format!(
                "{what} cannot be derived for enums with a where clause"
            ));
        }
    };

    let mut variants = Vec::new();
    let mut iter = body.stream().into_iter().peekable();
    while let Some(tt) = iter.next() {
        match tt {
            // Variant attribute: `#` followed by a `[...]` group.
            TokenTree::Punct(p) if p.as_char() == '#' => {
                iter.next();
            }
            TokenTree::Punct(p) if p.as_char() == ',' => {}
            TokenTree::Ident(id) => {
                let variant = id.to_string();
                match iter.peek() {
                    Some(TokenTree::Group(_)) => {
                        return Err(format!(
                            "variant `{variant}` has fields; {what} needs a fieldless enum"
                        ));
                    }
                    Some(TokenTree::Punct(p)) if p.as_char() == '=' => {
                        if !allow_discriminants {
                            return Err(format!(
                                "variant `{variant}` has an explicit discriminant; \
                                 {what} positions follow declaration order"
                            ));
                        }
                        // Skip the discriminant expression, up to a comma
                        // outside any generic arguments. In an expression,
                        // generics open only after `::` (`pick::<1, 2>()`) or
                        // at the start (`<T as Tr>::X`); elsewhere `<` and
                        // `>` are operators (`1 << 2`, `a > b`).
                        let mut depth = 0i32;
                        let mut prev: Option<TokenTree> = None;
                        while let Some(t) = iter.peek() {
                            let after_path_sep =
                                matches!(&prev, Some(TokenTree::Punct(p)) if p.as_char() == ':');
                            let at_start = prev.is_none();
                            match t {
                                TokenTree::Punct(p) if p.as_char() == ',' && depth == 0 => break,
                                TokenTree::Punct(p)
                                    if p.as_char() == '<'
                                        && (depth > 0 || after_path_sep || at_start) =>
                                {
                                    depth += 1
                                }
                                TokenTree::Punct(p) if p.as_char() == '>' && depth > 0 => {
                                    depth -= 1
                                }
                                _ => {}
                            }
                            prev = Some(t.clone());
                            iter.next();
                        }
                    }
                    _ => {}
                }
                variants.push(variant);
            }
            other => return Err(format!("unexpected token `{other}` in enum body")),
        }
    }
    Ok((name, variants))
}
