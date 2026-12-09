//! A minimal quasi-quoter: glue code is written as a string with
//! placeholder identifiers `__S0`, `__S1`, …, and user tokens are spliced in
//! as real token trees. User code is never printed and re-parsed, so its
//! spans, hygiene and `$crate` paths survive.

use proc_macro::{Group, TokenStream, TokenTree};

/// Parse `code` and replace each `__S<n>` identifier with `slots[n]`.
pub fn q(code: &str, slots: &[TokenStream]) -> TokenStream {
    let parsed: TokenStream = code
        .parse()
        .unwrap_or_else(|e| panic!("adars_derive generated invalid Rust ({e:?}): {code}"));
    fill(parsed, slots)
}

fn fill(ts: TokenStream, slots: &[TokenStream]) -> TokenStream {
    let mut out = Vec::new();
    for tt in ts {
        match tt {
            TokenTree::Ident(ref i) => match slot_index(&i.to_string()) {
                Some(n) => out.extend(slots[n].clone()),
                None => out.push(tt),
            },
            TokenTree::Group(g) => {
                let mut ng = Group::new(g.delimiter(), fill(g.stream(), slots));
                ng.set_span(g.span());
                out.push(TokenTree::Group(ng));
            }
            other => out.push(other),
        }
    }
    out.into_iter().collect()
}

fn slot_index(name: &str) -> Option<usize> {
    let digits = name.strip_prefix("__S")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// A token stream from token trees.
pub fn stream(tokens: impl IntoIterator<Item = TokenTree>) -> TokenStream {
    tokens.into_iter().collect()
}

/// `compile_error!(msg)`.
pub fn error(msg: &str) -> TokenStream {
    q(&format!("::core::compile_error!({msg:?});"), &[])
}
