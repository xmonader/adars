//! `#[never_panics]` and `#[total]`: a promise that a function cannot panic
//! (and, for `total`, terminates), proved by Kani when the `kani` feature is
//! on. Everywhere else the function is left exactly as written.
//!
//! Under Kani the attribute adds two `cfg(kani)` items next to the function:
//! a helper with the function's own parameter list, which assumes the
//! preconditions and makes the call, and a `#[kani::proof]` harness that
//! builds every argument with `kani::any()` and calls the helper. The helper
//! exists so that conditions written against `self` and the parameter names
//! mean the same thing in the proof as in the contract.

use proc_macro::{Delimiter, Group, Ident, Span, TokenStream, TokenTree};

use crate::contracts::{
    CONSUMED, IGNORE, KANI, Kind, Tokens, is_consumed, is_ident, is_punct, split_check, split_fn,
};
use crate::quote::{q, stream};

#[derive(Clone, Copy, PartialEq)]
pub enum Promise {
    NeverPanics,
    Total,
}

impl Promise {
    fn attr(self) -> &'static str {
        match self {
            Promise::NeverPanics => "never_panics",
            Promise::Total => "total",
        }
    }
}

struct Options {
    /// A function without a receiver that lives in an `impl` block.
    assoc: bool,
    /// Promise only: the user writes the harness.
    manual: bool,
    unwind: Option<Literal>,
}

type Literal = proc_macro::Literal;

fn parse_options(args: TokenStream, promise: Promise) -> Result<Options, String> {
    let mut o = Options {
        assoc: false,
        manual: false,
        unwind: None,
    };
    let tokens: Tokens = args.into_iter().collect();
    let usage = format!(
        "#[{0}] takes `assoc`, `manual`{1}",
        promise.attr(),
        if promise == Promise::Total {
            " and `unwind = N`"
        } else {
            ""
        }
    );
    for part in tokens.split(|t| is_punct(t, ',')) {
        match part {
            [] => {}
            [TokenTree::Ident(i)] if i.to_string() == "assoc" => o.assoc = true,
            [TokenTree::Ident(i)] if i.to_string() == "manual" => o.manual = true,
            [TokenTree::Ident(i), eq, TokenTree::Literal(n)]
                if i.to_string() == "unwind"
                    && is_punct(eq, '=')
                    && promise == Promise::Total
                    && n.to_string()
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b == b'_') =>
            {
                o.unwind = Some(n.clone());
            }
            _ => return Err(usage),
        }
    }
    Ok(o)
}

/// An attribute `#[a::b::c(args)]`: its path identifiers and parenthesised
/// arguments, if any.
fn attr_parts(g: &Group) -> Option<(Vec<String>, Option<TokenStream>)> {
    if g.delimiter() != Delimiter::Bracket {
        return None;
    }
    let tokens: Tokens = g.stream().into_iter().collect();
    parts_of(&tokens)
}

fn parts_of(tokens: &[TokenTree]) -> Option<(Vec<String>, Option<TokenStream>)> {
    let (args, path) = match tokens.split_last() {
        Some((TokenTree::Group(a), p)) if a.delimiter() == Delimiter::Parenthesis => {
            (Some(a.stream()), p)
        }
        _ => (None, tokens),
    };
    let mut idents = Vec::new();
    for t in path {
        match t {
            TokenTree::Ident(i) => idents.push(i.to_string()),
            TokenTree::Punct(p) if p.as_char() == ':' => {}
            _ => return None,
        }
    }
    Some((idents, args))
}

/// `name` or `adars::name`.
fn is_adars(path: &[String], name: &str) -> bool {
    match path {
        [n] => n == name,
        [c, n] => c == "adars" && n == name,
        _ => false,
    }
}

/// Every precondition visible on the item: `#[pre(..)]` not yet expanded,
/// and the Kani `requires` that an earlier expansion (or the user) left.
fn preconditions(head: &[TokenTree], fn_name: &str) -> Result<Vec<TokenStream>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < head.len() {
        if let (true, TokenTree::Group(g)) = (is_punct(&head[i], '#'), &head[i + 1]) {
            i += 2;
            let Some((path, args)) = attr_parts(g) else {
                continue;
            };
            if let Some(args) = args.clone() {
                if is_adars(&path, "pre") && !is_consumed(&args) {
                    out.push(split_check(args, Kind::Pre, fn_name)?.cond);
                    continue;
                }
                if is_adars(&path, "__kani_requires")
                    || path.ends_with(&["kani".into(), "requires".into()])
                {
                    out.push(args);
                    continue;
                }
            }
            if path == ["cfg_attr"] {
                let inner: Tokens = args.into_iter().flatten().collect();
                // `cfg_attr(kani, kani::requires(c), ..)`
                let mut parts = inner.split(|t| is_punct(t, ','));
                let cond = parts.next().unwrap_or(&[]);
                if !matches!(cond, [TokenTree::Ident(c)] if c.to_string() == "kani") {
                    continue;
                }
                for part in parts {
                    if let Some((p, Some(a))) = parts_of(part) {
                        if p.ends_with(&["kani".into(), "requires".into()]) {
                            out.push(a);
                        }
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    Ok(out)
}

/// Whether the head carries `#[name]` (not yet consumed).
fn has_sibling(head: &[TokenTree], name: &str) -> bool {
    head.windows(2).any(|w| match (&w[0], &w[1]) {
        (h, TokenTree::Group(g)) if is_punct(h, '#') => matches!(
            attr_parts(g),
            Some((p, a)) if is_adars(&p, name) && !a.as_ref().is_some_and(is_consumed)
        ),
        _ => false,
    })
}

/// Mark every `#[name(..)]` on the head as consumed: it stays (so its
/// import counts as used) but expands to nothing.
fn consume_sibling(head: &mut Tokens, name: &str) {
    for i in 1..head.len() {
        if !is_punct(&head[i - 1], '#') {
            continue;
        }
        let TokenTree::Group(g) = &head[i] else {
            continue;
        };
        let Some((p, a)) = attr_parts(g) else {
            continue;
        };
        if !is_adars(&p, name) || a.as_ref().is_some_and(is_consumed) {
            continue;
        }
        let mut t: Tokens = g.stream().into_iter().collect();
        if a.is_some() {
            t.pop();
        }
        let marker = TokenTree::Ident(Ident::new(CONSUMED, Span::call_site()));
        t.push(TokenTree::Group(Group::new(
            Delimiter::Parenthesis,
            stream([marker]),
        )));
        let mut ng = Group::new(Delimiter::Bracket, stream(t));
        ng.set_span(g.span());
        head[i] = TokenTree::Group(ng);
    }
}

enum Arg {
    /// `self`, `&self`, `&mut self`: how it is passed, then.
    Receiver(Pass),
    Named(Pass, TokenTree, Tokens),
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Value,
    Ref,
    RefMut,
}

fn unsupported_type(name: &str, ty: &[TokenTree]) -> Option<String> {
    let bad = ty.iter().any(|t| is_ident(t, "impl") || is_ident(t, "dyn"))
        || matches!(ty.first(), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket
            && !g.stream().into_iter().any(|t| is_punct(&t, ';')))
        || matches!(ty.first(), Some(TokenTree::Ident(i)) if i.to_string() == "str");
    bad.then(|| {
        format!(
            "cannot build an argument of an unsized or `impl`/`dyn` type for `{name}`; \
             take an owned or fixed-size type, or write the harness by hand and mark the \
             attribute `manual`"
        )
    })
}

fn parse_params(params: &Group, name: &str) -> Result<Vec<Arg>, String> {
    let mut args = Vec::new();
    let tokens: Tokens = params.stream().into_iter().collect();
    let mut angles = crate::contracts::Angles::default();
    let mut segs: Vec<Tokens> = vec![Vec::new()];
    for t in tokens {
        angles.step(&t);
        if angles.depth == 0 && is_punct(&t, ',') {
            segs.push(Vec::new());
        } else {
            segs.last_mut().expect("one segment").push(t);
        }
    }
    for mut seg in segs {
        // Parameter attributes.
        while seg.len() >= 2 && is_punct(&seg[0], '#') && matches!(seg[1], TokenTree::Group(_)) {
            seg.drain(..2);
        }
        if seg.is_empty() {
            continue;
        }
        let Some(self_at) = seg.iter().position(|t| is_ident(t, "self")) else {
            let ok = |i: usize| matches!(seg.get(i), Some(TokenTree::Ident(_)));
            let at = if is_ident(&seg[0], "mut") { 1 } else { 0 };
            if !(ok(at) && seg.get(at + 1).is_some_and(|c| is_punct(c, ':'))) {
                return Err(format!(
                    "`{name}`: every parameter must be a plain `name: Type` so the proof harness \
                     can build it; destructuring patterns are not supported"
                ));
            }
            let mut ty = seg[at + 2..].to_vec();
            let mut pass = Pass::Value;
            if ty.first().is_some_and(|t| is_punct(t, '&')) {
                ty.remove(0);
                pass = Pass::Ref;
                if ty.first().is_some_and(|t| is_punct(t, '\'')) {
                    ty.drain(..2.min(ty.len()));
                }
                if ty.first().is_some_and(|t| is_ident(t, "mut")) {
                    ty.remove(0);
                    pass = Pass::RefMut;
                }
            }
            if let Some(e) = unsupported_type(name, &ty) {
                return Err(e);
            }
            args.push(Arg::Named(pass, seg[at].clone(), ty));
            continue;
        };
        if seg[self_at + 1..].iter().any(|t| is_punct(t, ':')) || self_at + 1 != seg.len() {
            return Err(format!(
                "`{name}`: only `self`, `&self` and `&mut self` receivers are supported"
            ));
        }
        let pass = if !seg[..self_at].iter().any(|t| is_punct(t, '&')) {
            Pass::Value
        } else if seg[..self_at].iter().any(|t| is_ident(t, "mut")) {
            Pass::RefMut
        } else {
            Pass::Ref
        };
        args.push(Arg::Receiver(pass));
    }
    Ok(args)
}

fn ident(s: &str) -> TokenStream {
    stream([TokenTree::Ident(Ident::new(s, Span::call_site()))])
}

fn harness(
    promise: Promise,
    f: &crate::contracts::FnItem,
    opts: &Options,
    conds: &[TokenStream],
) -> Result<TokenStream, String> {
    let name = &f.name;
    let label = promise.attr();
    if f.is_async {
        return Err(format!(
            "#[{label}] cannot build a proof harness for async fn `{name}`; mark it `manual`"
        ));
    }
    if f.head.iter().any(|t| is_ident(t, "unsafe")) {
        return Err(format!(
            "#[{label}] cannot build a proof harness for unsafe fn `{name}`: its callers must \
             uphold conditions the harness does not know; mark it `manual`"
        ));
    }
    // Generics: the token after `fn name`.
    let at = (0..f.head.len())
        .position(|i| {
            is_ident(&f.head[i], "fn")
                && matches!(f.head.get(i + 1), Some(TokenTree::Ident(n)) if n.to_string() == *name)
        })
        .unwrap_or(0);
    if f.head.get(at + 2).is_some_and(|t| is_punct(t, '<')) {
        return Err(format!(
            "#[{label}] needs concrete argument types to build a proof harness, but `{name}` is \
             generic; add `manual` to keep the promise and write the harness by hand"
        ));
    }
    let args = parse_params(&f.params, name)?;
    let has_self = args.iter().any(|a| matches!(a, Arg::Receiver(_)));
    let in_impl = has_self || opts.assoc;

    let mut lets = TokenStream::new();
    let mut passed = TokenStream::new();
    let mut forwarded = TokenStream::new();
    for (n, a) in args.iter().enumerate() {
        let local = ident(&format!("__adars_arg_{n}"));
        let (pass, ty, fwd) = match a {
            Arg::Receiver(p) => (*p, ident("Self"), ident("self")),
            Arg::Named(p, id, ty) => (*p, stream(ty.iter().cloned()), stream([id.clone()])),
        };
        lets.extend(q(
            "#[allow(unused_mut)] let mut __S0: __S1 = kani::any();",
            &[local.clone(), ty],
        ));
        let arg = match pass {
            Pass::Value => q("__S0,", &[local]),
            Pass::Ref => q("&__S0,", &[local]),
            Pass::RefMut => q("&mut __S0,", &[local]),
        };
        passed.extend(arg);
        forwarded.extend(q("__S0,", &[fwd]));
    }

    let helper = format!("__adars_{label}_args_{name}");
    let proof = format!("__adars_{label}_{name}");
    let call = if has_self {
        let rest: TokenStream = args
            .iter()
            .filter_map(|a| match a {
                Arg::Named(_, id, _) => Some(q("__S0,", &[stream([id.clone()])])),
                _ => None,
            })
            .flatten()
            .collect();
        q(&format!("self.{name}(__S0)"), &[rest])
    } else if in_impl {
        q(&format!("Self::{name}(__S0)"), &[forwarded])
    } else {
        q(&format!("{name}(__S0)"), &[forwarded])
    };
    let mut assume = q("true", &[]);
    for c in conds {
        assume = q("__S0 && (__S1)", &[assume, c.clone()]);
    }
    let helper_params = TokenTree::Group(f.params.clone());
    let mut out = q(
        &format!(
            "#[cfg(kani)] #[allow(dead_code, unused_variables, unused_mut, unused_parens)] \
             fn {helper} __S0 {{ kani::assume(__S1); let _ = __S2; }}"
        ),
        &[stream([helper_params]), assume, call],
    );
    let path = if in_impl {
        format!("Self::{helper}")
    } else {
        helper
    };
    let unwind = match &opts.unwind {
        Some(n) => q(
            "#[kani::unwind(__S0)]",
            &[stream([TokenTree::Literal(n.clone())])],
        ),
        None => TokenStream::new(),
    };
    out.extend(q(
        &format!(
            "#[cfg(kani)] #[kani::proof] __S0 #[allow(dead_code)] fn {proof}() {{ __S1 {path}(__S2); }}"
        ),
        &[unwind, lets, passed],
    ));
    Ok(out)
}

pub fn expand(
    promise: Promise,
    args: TokenStream,
    item: TokenStream,
) -> Result<TokenStream, String> {
    if IGNORE || is_consumed(&args) {
        return Ok(item);
    }
    let opts = parse_options(args, promise)?;
    let (mut f, _) = split_fn(item, false)?;
    let mut extra = TokenStream::new();
    if KANI && !opts.manual {
        let other = match promise {
            Promise::Total => {
                consume_sibling(&mut f.head, "never_panics");
                false
            }
            Promise::NeverPanics => has_sibling(&f.head, "total"),
        };
        // `total` proves everything `never_panics` does.
        if !other {
            let conds = preconditions(&f.head, &f.name)?;
            // A function the harness cannot call is reported only when Kani
            // runs: `cargo build --features kani` (clippy, docs, tests of
            // a crate forwarding the feature) still compiles.
            extra = harness(promise, &f, &opts, &conds).unwrap_or_else(|e| {
                q(
                    "#[cfg(kani)] ::core::compile_error! { __S0 }",
                    &[crate::contracts::str_lit(&e)],
                )
            });
        }
    }
    let mut out = f.head;
    out.push(TokenTree::Group(f.body));
    out.extend(extra);
    Ok(stream(out))
}
