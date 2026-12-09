//! `#[pre]`, `#[post]` and `#[invariant]`: Ada's `Pre`, `Post` and
//! `Type_Invariant` aspects.
//!
//! Parsing uses `proc_macro` alone. Only the parts of a function signature
//! that matter are located (name, qualifiers, return type, body), and every
//! other token is passed through untouched.

use proc_macro::{Delimiter, Group, Spacing, TokenStream, TokenTree};

/// With the `assertion-policy-ignore` feature (Ada's
/// `pragma Assertion_Policy (Ignore)`), contracts compile to nothing.
const IGNORE: bool = cfg!(feature = "assertion-policy-ignore");

type Tokens = Vec<TokenTree>;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Pre,
    Post,
}

struct Check {
    cond: TokenStream,
    msg: String,
}

/// A function item split around its body.
struct FnItem {
    /// Every token before the body, contract attributes removed.
    head: Tokens,
    body: Group,
    name: String,
    is_async: bool,
    is_const: bool,
    params: Group,
    ret: Option<Tokens>,
}

// ---------------------------------------------------------------- helpers

fn is_ident(tt: &TokenTree, s: &str) -> bool {
    matches!(tt, TokenTree::Ident(i) if i.to_string() == s)
}

fn is_punct(tt: &TokenTree, c: char) -> bool {
    matches!(tt, TokenTree::Punct(p) if p.as_char() == c)
}

/// Whether `tokens[i]` is the `fn` keyword of a function item: followed by
/// a name, unlike the `fn` of a function-pointer type such as `fn() -> u8`.
fn is_fn_keyword(tokens: &[TokenTree], i: usize) -> bool {
    is_ident(&tokens[i], "fn") && matches!(tokens.get(i + 1), Some(TokenTree::Ident(_)))
}

fn has_fn_item(tokens: &[TokenTree]) -> bool {
    (0..tokens.len()).any(|i| is_fn_keyword(tokens, i))
}

fn to_stream(tokens: impl IntoIterator<Item = TokenTree>) -> TokenStream {
    tokens.into_iter().collect()
}

fn parse(code: &str) -> TokenStream {
    code.parse().unwrap_or_else(|e| panic!("adars_derive generated invalid Rust ({e:?}): {code}"))
}

pub fn error(msg: &str) -> TokenStream {
    parse(&format!("::core::compile_error!({msg:?});"))
}

/// Contract source text for panic messages, with the token printer's extra
/// spaces trimmed.
fn pretty(ts: &TokenStream) -> String {
    let mut s = ts.to_string();
    for (from, to) in [(" . ", "."), (" (", "("), ("( ", "("), (" )", ")"), (" [", "["), (" ,", ","), ("& self", "&self"), ("& mut ", "&mut "), (" :: ", "::"), ("! ", "!")] {
        s = s.replace(from, to);
    }
    s
}

/// A string literal for `panic!("{}", ..)`: never a format string, so braces
/// in the contract text are safe.
fn lit(s: &str) -> String {
    format!("{s:?}")
}

/// Split `cond, "message"` into its parts.
fn split_check(args: TokenStream, kind: &str, fn_name: &str) -> Result<Check, String> {
    let tokens: Tokens = args.into_iter().collect();
    if tokens.is_empty() {
        return Err(format!("#[{kind}] needs a condition"));
    }
    let n = tokens.len();
    let (cond, message) = if n >= 2
        && is_punct(&tokens[n - 2], ',')
        && matches!(&tokens[n - 1], TokenTree::Literal(l) if l.to_string().starts_with('"'))
    {
        (to_stream(tokens[..n - 2].iter().cloned()), Some(tokens[n - 1].to_string()))
    } else {
        (to_stream(tokens), None)
    };
    let label = match kind {
        "pre" => "precondition",
        "post" => "postcondition",
        other => other,
    };
    let mut msg = format!("{label} failed in `{fn_name}`: {}", pretty(&cond));
    if let Some(m) = message {
        // The literal keeps its quotes; strip them for the message.
        msg.push_str(&format!(" ({})", m.trim_matches('"')));
    }
    Ok(Check { cond, msg })
}

/// If `group` is the `[...]` of one of our contract attributes, its kind and
/// arguments. Accepts `pre(..)`, `post(..)`, `adars::pre(..)` and
/// `::adars::post(..)`.
fn contract_attr(group: &Group) -> Option<(Kind, TokenStream)> {
    if group.delimiter() != Delimiter::Bracket {
        return None;
    }
    let tokens: Tokens = group.stream().into_iter().collect();
    let (args, path) = tokens.split_last()?;
    let TokenTree::Group(args) = args else { return None };
    if args.delimiter() != Delimiter::Parenthesis {
        return None;
    }
    let idents: Vec<String> = path
        .iter()
        .filter_map(|t| match t {
            TokenTree::Ident(i) => Some(i.to_string()),
            TokenTree::Punct(p) if p.as_char() == ':' => None,
            _ => Some(String::from("?")),
        })
        .collect();
    let kind = match idents.as_slice() {
        [k] => k,
        [krate, k] if krate == "adars" => k,
        _ => return None,
    };
    match kind.as_str() {
        "pre" => Some((Kind::Pre, args.stream())),
        "post" => Some((Kind::Post, args.stream())),
        _ => None,
    }
}

// ---------------------------------------------------------------- parsing

/// Split a function item. Sibling `#[pre]`/`#[post]` attributes are removed
/// from the head and returned, so one expansion handles them all in order.
fn split_fn(item: TokenStream) -> Result<(FnItem, Vec<(Kind, TokenStream)>), String> {
    let mut tokens: Tokens = item.into_iter().collect();
    let body = match tokens.pop() {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => g,
        _ => return Err("contracts can only be attached to functions with a body".into()),
    };

    let mut head = Tokens::new();
    let mut siblings = Vec::new();
    let mut iter = tokens.into_iter().peekable();
    let (mut is_async, mut is_const) = (false, false);
    let mut name = None;

    // Attributes and qualifiers, up to and including `fn name`.
    while let Some(tt) = iter.next() {
        if is_punct(&tt, '#') {
            if let Some(TokenTree::Group(g)) = iter.peek() {
                if let Some(found) = contract_attr(g) {
                    siblings.push(found);
                    iter.next();
                    continue;
                }
            }
        }
        if is_ident(&tt, "async") {
            is_async = true;
        }
        if is_ident(&tt, "const") {
            is_const = true;
        }
        let is_fn = is_ident(&tt, "fn") && matches!(iter.peek(), Some(TokenTree::Ident(_)));
        head.push(tt);
        if is_fn {
            match iter.next() {
                Some(TokenTree::Ident(n)) => {
                    name = Some(n.to_string());
                    head.push(TokenTree::Ident(n));
                }
                _ => return Err("expected a function name".into()),
            }
            break;
        }
    }
    let name = name.ok_or("contracts can only be attached to functions")?;

    // Generic parameters. `>` that ends a `->` arrow does not close a bracket.
    let mut depth = 0i32;
    let mut prev_dash = false;
    let params = loop {
        let tt = iter.next().ok_or("expected function parameters")?;
        match &tt {
            TokenTree::Punct(p) if p.as_char() == '<' => depth += 1,
            TokenTree::Punct(p) if p.as_char() == '>' && !prev_dash => depth -= 1,
            TokenTree::Group(g) if depth == 0 && g.delimiter() == Delimiter::Parenthesis => {
                let g = g.clone();
                head.push(tt);
                break g;
            }
            _ => {}
        }
        prev_dash = matches!(&tt, TokenTree::Punct(p) if p.as_char() == '-' && p.spacing() == Spacing::Joint);
        head.push(tt);
    };

    // Return type: after `->`, up to `where` or the end.
    let mut ret = None;
    let rest: Tokens = iter.collect();
    if rest.len() >= 2 && is_punct(&rest[0], '-') && is_punct(&rest[1], '>') {
        let end = rest.iter().position(|t| is_ident(t, "where")).unwrap_or(rest.len());
        ret = Some(rest[2..end].to_vec());
    }
    head.extend(rest);

    Ok((FnItem { head, body, name, is_async, is_const, params, ret }, siblings))
}

/// Replace every `old(expr)` in a postcondition with a fresh binding and
/// record `(binding, expr)`, so the value is captured before the body runs:
/// Ada's `X'Old`.
fn replace_old(ts: TokenStream, olds: &mut Vec<(String, TokenStream)>) -> TokenStream {
    let tokens: Tokens = ts.into_iter().collect();
    let mut out = Tokens::new();
    let mut i = 0;
    while i < tokens.len() {
        let tt = &tokens[i];
        if is_ident(tt, "old") {
            let not_path = i == 0 || !is_punct(&tokens[i - 1], '.') && !is_punct(&tokens[i - 1], ':');
            if let Some(TokenTree::Group(g)) = tokens.get(i + 1) {
                if not_path && g.delimiter() == Delimiter::Parenthesis {
                    let binding = format!("__adars_old_{}", olds.len());
                    let inner = replace_old(g.stream(), olds);
                    olds.push((binding.clone(), inner));
                    out.extend(parse(&binding));
                    i += 2;
                    continue;
                }
            }
        }
        match tt {
            TokenTree::Group(g) => {
                let mut ng = Group::new(g.delimiter(), replace_old(g.stream(), olds));
                ng.set_span(g.span());
                out.push(TokenTree::Group(ng));
            }
            other => out.push(other.clone()),
        }
        i += 1;
    }
    to_stream(out)
}

// ---------------------------------------------------------------- generation

fn check_code(check: &Check) -> String {
    format!(
        "if !({}) {{ ::core::panic!(\"{{}}\", {}); }}",
        check.cond,
        lit(&check.msg)
    )
}

/// Rebuild the function with its checks: preconditions, `old` captures, the
/// body run in a call-once closure (so `return` and `?` keep working), then
/// postconditions on `result`.
fn wrap(f: FnItem, pres: Vec<Check>, mut posts: Vec<Check>) -> Result<TokenStream, String> {
    let mut code = String::new();
    for p in &pres {
        code.push_str(&check_code(p));
    }
    let body = TokenTree::Group(f.body.clone()).to_string();

    if posts.is_empty() {
        code.push_str(&body);
    } else {
        if f.is_async {
            return Err(format!("#[post] is not supported on async fn `{}`", f.name));
        }
        if f.is_const {
            return Err(format!("#[post] is not supported on const fn `{}`", f.name));
        }
        let mut olds = Vec::new();
        for p in &mut posts {
            p.cond = replace_old(p.cond.clone(), &mut olds);
        }
        for (binding, expr) in &olds {
            code.push_str(&format!("let {binding} = ::core::clone::Clone::clone(&({expr}));"));
        }
        // `impl Trait` cannot be written as a closure's return type, so leave
        // it to inference there.
        let annotation = match &f.ret {
            Some(ret) if !ret.iter().any(|t| is_ident(t, "impl")) => {
                format!("-> {}", to_stream(ret.iter().cloned()))
            }
            _ => String::new(),
        };
        code.push_str(&format!(
            "#[allow(unused_mut)] let mut result = ::adars::__private::call_once(|| {annotation} {body});"
        ));
        for p in &posts {
            code.push_str(&check_code(p));
        }
        code.push_str("result");
    }

    let mut out = f.head;
    out.push(TokenTree::Group(Group::new(Delimiter::Brace, parse(&code))));
    Ok(to_stream(out))
}

/// Expand `#[pre(..)]` or `#[post(..)]` together with any sibling contract
/// attributes on the same function.
pub fn expand_fn(kind: Kind, args: TokenStream, item: TokenStream) -> Result<TokenStream, String> {
    let (f, siblings) = split_fn(item)?;
    if IGNORE {
        let mut out = f.head;
        out.push(TokenTree::Group(f.body));
        return Ok(to_stream(out));
    }
    let (mut pres, mut posts) = (Vec::new(), Vec::new());
    for (k, a) in std::iter::once((kind, args)).chain(siblings) {
        match k {
            Kind::Pre => pres.push(split_check(a, "pre", &f.name)?),
            Kind::Post => posts.push(split_check(a, "post", &f.name)?),
        }
    }
    wrap(f, pres, posts)
}

// ---------------------------------------------------------------- invariant

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

enum Receiver {
    None,
    ByRef,
    ByValue,
}

fn receiver(params: &Group) -> Receiver {
    let tokens: Tokens = params.stream().into_iter().collect();
    let first: Tokens = tokens.into_iter().take_while(|t| !is_punct(t, ',')).collect();
    if !first.iter().any(|t| is_ident(t, "self")) {
        return Receiver::None;
    }
    // `&self`, `&mut self`, `self: &Self`: borrowed. `self`, `mut self`,
    // `self: Box<Self>`: consumed.
    if first.iter().any(|t| is_punct(t, '&')) { Receiver::ByRef } else { Receiver::ByValue }
}

/// Split the items of an impl block. An item ends at a top-level `;`, or at
/// a brace group once the item contains `fn` (its body) or `!` (a macro
/// call).
fn split_items(body: TokenStream) -> Vec<Tokens> {
    let mut items = Vec::new();
    let mut cur = Tokens::new();
    let mut prev_hash = false;
    for tt in body {
        let ends = match &tt {
            TokenTree::Punct(p) => p.as_char() == ';',
            TokenTree::Group(g) => {
                g.delimiter() == Delimiter::Brace
                    && (has_fn_item(&cur) || cur.iter().any(|t| is_punct(t, '!')))
                    && !prev_hash
            }
            _ => false,
        };
        prev_hash = is_punct(&tt, '#');
        cur.push(tt);
        if ends {
            items.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        items.push(cur);
    }
    items
}

/// Expand `#[invariant(..)]` on an inherent impl block: on exit from every
/// `pub` method that borrows `self`, and from every `pub` function returning
/// `Self`, check the invariant. As in Ada, private helpers may break the
/// invariant temporarily.
pub fn expand_invariant(args: TokenStream, item: TokenStream) -> Result<TokenStream, String> {
    let mut tokens: Tokens = item.into_iter().collect();
    let body = match tokens.pop() {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => g,
        _ => return Err("#[invariant] must be placed on an impl block".into()),
    };
    if !tokens.iter().any(|t| is_ident(t, "impl")) {
        return Err("#[invariant] must be placed on an impl block".into());
    }
    let header_end = tokens.iter().position(|t| is_ident(t, "where")).unwrap_or(tokens.len());
    if tokens[..header_end].iter().any(|t| is_ident(t, "for")) {
        return Err("#[invariant] goes on an inherent impl block, not a trait impl".into());
    }
    // The type name: the last identifier before any `<` after the `impl<..>`.
    let self_name = {
        let mut depth = 0;
        let mut name = String::new();
        for t in &tokens[..header_end] {
            match t {
                TokenTree::Punct(p) if p.as_char() == '<' => depth += 1,
                TokenTree::Punct(p) if p.as_char() == '>' => depth -= 1,
                TokenTree::Ident(i) if depth == 0 && i.to_string() != "impl" && i.to_string() != "unsafe" => {
                    name = i.to_string()
                }
                _ => {}
            }
        }
        name
    };

    if args.is_empty() {
        return Err("#[invariant] needs a condition".into());
    }
    let text = pretty(&args);
    let check_fn = format!("__adars_invariant_{:x}", fnv(&text));
    let msg = format!("type invariant of `{self_name}` violated");

    let mut new_body = Tokens::new();
    for item in split_items(body.stream()) {
        let fn_pos = (0..item.len()).find(|&i| is_fn_keyword(&item, i));
        let is_pub_fn = fn_pos.is_some_and(|p| item[..p].iter().any(|t| is_ident(t, "pub")))
            && matches!(item.last(), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace);
        if IGNORE || !is_pub_fn {
            new_body.extend(item);
            continue;
        }
        let (mut f, siblings) = split_fn(to_stream(item.clone()))?;
        // Keep sibling contracts in place: they expand on their own later.
        if !siblings.is_empty() {
            f.head = item[..item.len() - 1].to_vec();
        }
        let ret_text = f.ret.as_ref().map(|r| to_stream(r.iter().cloned()).to_string());
        let returns_self = matches!(ret_text.as_deref(), Some(r) if r == "Self" || r == self_name);
        let returns_mut_ref = f
            .ret
            .as_ref()
            .is_some_and(|r| r.windows(2).any(|w| is_punct(&w[0], '&') && is_ident(&w[1], "mut")));
        let target = match receiver(&f.params) {
            Receiver::ByRef if !returns_mut_ref => Some("self"),
            _ if returns_self => Some("result"),
            _ => None,
        };
        match target {
            Some(target) => {
                let check = Check {
                    cond: parse(&format!("{target}.{check_fn}()")),
                    msg: format!("{msg} on exit from `{}`: {text}", f.name),
                };
                new_body.extend(wrap(f, Vec::new(), vec![check])?);
            }
            None => new_body.extend(item),
        }
    }
    if !IGNORE {
        new_body.extend(parse(&format!(
            "#[doc(hidden)] #[allow(dead_code)] #[inline] fn {check_fn}(&self) -> bool {{ {args} }}"
        )));
    }

    tokens.push(TokenTree::Group(Group::new(Delimiter::Brace, to_stream(new_body))));
    Ok(to_stream(tokens))
}
