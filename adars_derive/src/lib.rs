//! Derive macros for [`adars`](https://docs.rs/adars).
//!
//! Written against `proc_macro` alone, so the crate has no dependencies.

use proc_macro::{Delimiter, TokenStream, TokenTree};

mod contracts;
mod layout;

/// Precondition: Ada's `with Pre => Cond`. Checked when the function is
/// entered, before its body runs.
///
/// `#[pre(cond)]` or `#[pre(cond, "message")]`; stack several. A failed check
/// panics with the function name and the condition's text.
#[proc_macro_attribute]
pub fn pre(args: TokenStream, item: TokenStream) -> TokenStream {
    contracts::expand_fn(contracts::Kind::Pre, args, item).unwrap_or_else(|e| contracts::error(&e))
}

/// Postcondition: Ada's `with Post => Cond`. Checked when the function
/// returns, including early `return` and `?`.
///
/// Inside the condition, `result` is the return value and `old(expr)` is
/// `expr` cloned on entry (Ada's `X'Old`).
#[proc_macro_attribute]
pub fn post(args: TokenStream, item: TokenStream) -> TokenStream {
    contracts::expand_fn(contracts::Kind::Post, args, item).unwrap_or_else(|e| contracts::error(&e))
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
    contracts::expand_invariant(args, item).unwrap_or_else(|e| contracts::error(&e))
}

/// Derive `adars::Discrete` for a fieldless enum.
///
/// Positions follow declaration order, like Ada's `'Pos`. The enum must also
/// derive `Copy` and `Ord`. Explicit discriminants (`A = 5`) are rejected: a
/// derived `Ord` orders by discriminant, which could then disagree with the
/// declaration order that `index()` uses.
#[proc_macro_derive(Discrete)]
pub fn derive_discrete(input: TokenStream) -> TokenStream {
    finish(parse_enum(input, "Discrete", false).map(|(name, variants)| {
        let count = variants.len();
        let mut to_index = String::new();
        let mut from_index = String::new();
        for (i, v) in variants.iter().enumerate() {
            to_index.push_str(&format!("{name}::{v} => {i}usize,"));
            from_index.push_str(&format!("{i}usize => ::core::option::Option::Some({name}::{v}),"));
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
    }))
}

/// Derive `adars::BitField` for a fieldless enum: Ada's enumeration
/// representation clause.
///
/// Each variant is stored as its discriminant, so `enum Cmd { Read = 0x1,
/// Write = 0x4 }` gives the codes 1 and 4, and decoding any other code fails
/// the validity check. The field width is what the largest code needs. The
/// enum must be `Copy`.
#[proc_macro_derive(BitField)]
pub fn derive_bitfield(input: TokenStream) -> TokenStream {
    finish(parse_enum(input, "BitField", true).map(|(name, variants)| {
        let codes: Vec<String> = variants.iter().map(|v| format!("{name}::{v} as u64")).collect();
        let arms: String = variants
            .iter()
            .map(|v| format!("r if r == {name}::{v} as u64 => ::core::option::Option::Some({name}::{v}),"))
            .collect();
        format!(
            "#[automatically_derived]
            impl ::adars::BitField for {name} {{
                const BITS: u32 = {{
                    let codes: &[u64] = &[{codes}];
                    let mut max = 0u64;
                    let mut i = 0;
                    while i < codes.len() {{
                        if codes[i] > max {{ max = codes[i]; }}
                        i += 1;
                    }}
                    ::adars::layout::bits_for(max)
                }};
                #[inline]
                fn to_raw(self) -> u64 {{
                    self as u64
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
    layout::expand(args, item).unwrap_or_else(|e| contracts::error(&e))
}

/// Declare distinct types: `pub type Meters is new Decimal<9, 3>;`.
///
/// Each declaration creates a unique tag, a type alias for
/// `adars::Distinct<Base, Tag>`, and a constructor function named after the
/// type, so `Meters(x)` converts as in Ada. See `adars::Distinct`.
#[proc_macro]
pub fn distinct(input: TokenStream) -> TokenStream {
    finish(expand_distinct(input))
}

fn expand_distinct(input: TokenStream) -> Result<String, String> {
    let mut out = String::new();
    let mut iter = input.into_iter().peekable();
    while iter.peek().is_some() {
        let mut attrs = String::new();
        let mut vis = String::new();
        // Attributes, then visibility, up to `type`.
        loop {
            match iter.next() {
                Some(TokenTree::Punct(p)) if p.as_char() == '#' => match iter.next() {
                    Some(g @ TokenTree::Group(_)) => attrs.push_str(&format!("#{g} ")),
                    _ => return Err("expected an attribute after `#`".into()),
                },
                Some(TokenTree::Ident(id)) if id.to_string() == "type" => break,
                Some(tt) => vis.push_str(&format!("{tt} ")),
                None => return Err("expected `type Name is new Base;`".into()),
            }
        }
        let name = match iter.next() {
            Some(TokenTree::Ident(id)) => id.to_string(),
            _ => return Err("expected a type name after `type`".into()),
        };
        for kw in ["is", "new"] {
            match iter.next() {
                Some(TokenTree::Ident(id)) if id.to_string() == kw => {}
                _ => return Err(format!("expected `type {name} is new Base;`")),
            }
        }
        let mut base = String::new();
        loop {
            match iter.next() {
                Some(TokenTree::Punct(p)) if p.as_char() == ';' => break,
                Some(tt) => base.push_str(&format!("{tt} ")),
                None => return Err(format!("missing `;` after the declaration of `{name}`")),
            }
        }
        if base.trim().is_empty() {
            return Err(format!("`{name}` needs a base type"));
        }
        let tag = format!("__adars_distinct_{name}");
        out.push_str(&format!(
            "#[doc(hidden)] #[allow(non_camel_case_types)] {vis} enum {tag} {{}}
            impl ::adars::DistinctTag for {tag} {{ const NAME: &'static str = {name:?}; }}
            {attrs} {vis} type {name} = ::adars::Distinct<{base}, {tag}>;
            #[doc = {doc:?}] #[allow(non_snake_case)] #[inline]
            {vis} const fn {name}(base: {base}) -> {name} {{ ::adars::Distinct::new(base) }}",
            doc = format!("Convert to the distinct type `{name}`.")
        ));
    }
    Ok(out)
}

fn finish(code: Result<String, String>) -> TokenStream {
    match code {
        Ok(code) => code.parse().expect("adars_derive generated invalid Rust"),
        Err(msg) => contracts::error(&msg),
    }
}

/// The name and variants of a fieldless, non-generic enum.
fn parse_enum(input: TokenStream, what: &str, allow_discriminants: bool) -> Result<(String, Vec<String>), String> {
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
        _ => return Err(format!("{what} cannot be derived for enums with a where clause")),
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
                        return Err(format!("variant `{variant}` has fields; {what} needs a fieldless enum"));
                    }
                    Some(TokenTree::Punct(p)) if p.as_char() == '=' => {
                        if !allow_discriminants {
                            return Err(format!(
                                "variant `{variant}` has an explicit discriminant; \
                                 {what} positions follow declaration order"
                            ));
                        }
                        // Skip the discriminant expression.
                        while let Some(t) = iter.peek() {
                            if matches!(t, TokenTree::Punct(p) if p.as_char() == ',') {
                                break;
                            }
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
