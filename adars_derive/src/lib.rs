//! Derive macros for [`adars`](https://docs.rs/adars).
//!
//! Written against `proc_macro` alone, so the crate has no dependencies.

use proc_macro::{Delimiter, TokenStream, TokenTree};

mod contracts;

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
    match expand(input) {
        Ok(code) => code.parse().expect("adars_derive generated invalid Rust"),
        Err(msg) => format!("::core::compile_error!({msg:?});").parse().unwrap(),
    }
}

fn expand(input: TokenStream) -> Result<String, String> {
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
                    return Err("Discrete can only be derived for fieldless enums".into());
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
            return Err("Discrete cannot be derived for generic enums".into());
        }
        _ => return Err("Discrete cannot be derived for enums with a where clause".into()),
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
                            "variant `{variant}` has fields; Discrete needs a fieldless enum"
                        ));
                    }
                    Some(TokenTree::Punct(p)) if p.as_char() == '=' => {
                        return Err(format!(
                            "variant `{variant}` has an explicit discriminant; \
                             Discrete positions follow declaration order"
                        ));
                    }
                    _ => {}
                }
                variants.push(variant);
            }
            other => return Err(format!("unexpected token `{other}` in enum body")),
        }
    }

    let count = variants.len();
    let mut to_index = String::new();
    let mut from_index = String::new();
    for (i, v) in variants.iter().enumerate() {
        to_index.push_str(&format!("{name}::{v} => {i}usize,"));
        from_index.push_str(&format!("{i}usize => ::core::option::Option::Some({name}::{v}),"));
    }

    Ok(format!(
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
    ))
}
