//! `#[pre]`, `#[post]` and `#[invariant]`: Ada's `Pre`, `Post` and
//! `Type_Invariant` aspects.
//!
//! Parsing uses `proc_macro` alone. Only the parts of a function signature
//! that matter are located (attributes, qualifiers, name, parameters, return
//! type, body). Every other token is passed through untouched, and user
//! tokens are spliced into the output as token trees (see `quote`), never
//! printed and re-parsed.

use proc_macro::{Delimiter, Group, Ident, Literal, Spacing, Span, TokenStream, TokenTree};

use crate::pretty::pretty;
use crate::quote::{q, stream};

/// With the `assertion-policy-ignore` feature (Ada's
/// `pragma Assertion_Policy (Ignore)`), contracts compile to nothing.
pub(crate) const IGNORE: bool = cfg!(feature = "assertion-policy-ignore");

/// With the `kani` feature, contracts are also emitted as Kani function
/// contracts under `cfg(kani)`.
pub(crate) const KANI: bool = cfg!(feature = "kani");

/// Arguments that mark a contract attribute already handled by a sibling's
/// expansion. It stays on the item, so its import counts as used, and
/// expands to nothing.
pub(crate) const CONSUMED: &str = "__adars_consumed";

/// What a postcondition's `result` becomes. Every `result` in a condition
/// is renamed to this one identifier with one span, so the binding and its
/// uses resolve together even when the condition comes from another macro's
/// expansion (whose `result` token carries a different hygiene context).
const RET: &str = "__adars_ret";

pub(crate) type Tokens = Vec<TokenTree>;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Pre,
    Post,
    /// Internal: an invariant's entry assumption, for Kani.
    KaniRequires,
    /// Internal: an invariant's exit condition, for Kani.
    KaniEnsures,
}

pub(crate) struct Check {
    pub(crate) cond: TokenStream,
    /// The panic message: a string literal, or a `concat!` of literals.
    msg: TokenStream,
}

/// A function item split around its body.
pub(crate) struct FnItem {
    /// Every token before the body.
    pub(crate) head: Tokens,
    pub(crate) body: Group,
    pub(crate) name: String,
    pub(crate) is_async: bool,
    pub(crate) is_const: bool,
    pub(crate) params: Group,
    pub(crate) ret: Option<Tokens>,
}

// ---------------------------------------------------------------- helpers

pub(crate) fn is_ident(tt: &TokenTree, s: &str) -> bool {
    matches!(tt, TokenTree::Ident(i) if i.to_string() == s)
}

pub(crate) fn is_punct(tt: &TokenTree, c: char) -> bool {
    matches!(tt, TokenTree::Punct(p) if p.as_char() == c)
}

/// Whether `tokens[i]` is the `fn` keyword of a function item: followed by
/// a name, unlike the `fn` of a function-pointer type such as `fn() -> u8`.
fn is_fn_keyword(tokens: &[TokenTree], i: usize) -> bool {
    is_ident(&tokens[i], "fn") && matches!(tokens.get(i + 1), Some(TokenTree::Ident(_)))
}

/// Tracks `<`/`>` nesting in a token sequence. A `>` that ends a `->` arrow
/// closes nothing.
#[derive(Default)]
pub(crate) struct Angles {
    pub(crate) depth: i32,
    prev_dash: bool,
}

impl Angles {
    pub(crate) fn step(&mut self, tt: &TokenTree) {
        match tt {
            TokenTree::Punct(p) if p.as_char() == '<' => self.depth += 1,
            TokenTree::Punct(p) if p.as_char() == '>' && !self.prev_dash => self.depth -= 1,
            _ => {}
        }
        self.prev_dash = matches!(tt, TokenTree::Punct(p) if p.as_char() == '-' && p.spacing() == Spacing::Joint);
    }
}

pub(crate) fn str_lit(s: &str) -> TokenStream {
    stream([TokenTree::Literal(Literal::string(s))])
}

/// Whether a literal token is a string literal usable as a message:
/// `"..."` or a raw string `r"..."` / `r#"..."#`.
pub(crate) fn is_message_literal(l: &Literal) -> bool {
    let s = l.to_string();
    s.starts_with('"') || s.starts_with("r\"") || s.starts_with("r#")
}

/// Split `cond` or `cond, "message"` into a check.
pub(crate) fn split_check(args: TokenStream, kind: Kind, fn_name: &str) -> Result<Check, String> {
    let tokens: Tokens = args.into_iter().collect();
    let label = match kind {
        Kind::Pre => "precondition",
        _ => "postcondition",
    };
    if tokens.is_empty() {
        return Err(format!("{label} on `{fn_name}` needs a condition"));
    }
    let n = tokens.len();
    let has_msg = n >= 2
        && is_punct(&tokens[n - 2], ',')
        && matches!(&tokens[n - 1], TokenTree::Literal(l) if is_message_literal(l));
    let cond = if has_msg {
        stream(tokens[..n - 2].iter().cloned())
    } else {
        stream(tokens.iter().cloned())
    };
    let text = format!("{label} failed in `{fn_name}`: {}", pretty(&cond));
    // `concat!` handles the user's escapes and raw strings exactly.
    let msg = if has_msg {
        q(
            "::core::concat!(__S0, \" (\", __S1, \")\")",
            &[str_lit(&text), stream([tokens[n - 1].clone()])],
        )
    } else {
        str_lit(&text)
    };
    Ok(Check { cond, msg })
}

/// If `group` is the `[...]` of one of our contract attributes, its kind and
/// arguments. Accepts `pre(..)`, `adars::pre(..)` and `::adars::pre(..)`,
/// and likewise for `post` and the internal Kani forms.
fn contract_attr(group: &Group) -> Option<(Kind, TokenStream)> {
    if group.delimiter() != Delimiter::Bracket {
        return None;
    }
    let tokens: Tokens = group.stream().into_iter().collect();
    let (args, path) = tokens.split_last()?;
    let TokenTree::Group(args) = args else {
        return None;
    };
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
        [k] => k.as_str(),
        [krate, k] if krate == "adars" => k.as_str(),
        _ => return None,
    };
    let kind = match kind {
        "pre" => Kind::Pre,
        "post" => Kind::Post,
        "__kani_requires" => Kind::KaniRequires,
        "__kani_ensures" => Kind::KaniEnsures,
        _ => return None,
    };
    Some((kind, args.stream()))
}

pub(crate) fn is_consumed(args: &TokenStream) -> bool {
    let tokens: Tokens = args.clone().into_iter().collect();
    matches!(tokens.as_slice(), [TokenTree::Ident(i)] if i.to_string() == CONSUMED)
}

/// `group` with its arguments replaced by the consumed marker.
fn mark_consumed(group: &Group) -> Group {
    let mut tokens: Tokens = group.stream().into_iter().collect();
    let last = tokens.len() - 1;
    let marker = TokenTree::Ident(Ident::new(CONSUMED, Span::call_site()));
    tokens[last] = TokenTree::Group(Group::new(Delimiter::Parenthesis, stream([marker])));
    let mut g = Group::new(Delimiter::Bracket, stream(tokens));
    g.set_span(group.span());
    g
}

// ---------------------------------------------------------------- parsing

/// Split a function item. With `collect`, sibling contract attributes are
/// gathered (and left in the head marked as consumed), so one expansion
/// handles them all in order.
pub(crate) fn split_fn(
    item: TokenStream,
    collect: bool,
) -> Result<(FnItem, Vec<(Kind, TokenStream)>), String> {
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
                let g = g.clone();
                iter.next();
                head.push(tt);
                match contract_attr(&g) {
                    Some((kind, args)) if collect && !is_consumed(&args) => {
                        siblings.push((kind, args));
                        head.push(TokenTree::Group(mark_consumed(&g)));
                    }
                    _ => head.push(TokenTree::Group(g)),
                }
                continue;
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
            let n = iter.next().expect("peeked");
            name = Some(n.to_string());
            head.push(n);
            break;
        }
    }
    let name = name.ok_or("contracts can only be attached to functions")?;

    // Generic parameters, then the parameter list.
    let mut angles = Angles::default();
    let params = loop {
        let tt = iter.next().ok_or("expected function parameters")?;
        if let TokenTree::Group(g) = &tt {
            if angles.depth == 0 && g.delimiter() == Delimiter::Parenthesis {
                let g = g.clone();
                head.push(tt);
                break g;
            }
        }
        angles.step(&tt);
        head.push(tt);
    };

    // Return type: after `->`, up to a top-level `where` or the end.
    let rest: Tokens = iter.collect();
    let mut ret = None;
    if rest.len() >= 2 && is_punct(&rest[0], '-') && is_punct(&rest[1], '>') {
        let mut angles = Angles::default();
        let mut end = rest.len();
        for (i, t) in rest.iter().enumerate().skip(2) {
            if angles.depth == 0 && is_ident(t, "where") {
                end = i;
                break;
            }
            angles.step(t);
        }
        ret = Some(rest[2..end].to_vec());
    }
    head.extend(rest);

    Ok((
        FnItem {
            head,
            body,
            name,
            is_async,
            is_const,
            params,
            ret,
        },
        siblings,
    ))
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
            let not_path =
                i == 0 || !is_punct(&tokens[i - 1], '.') && !is_punct(&tokens[i - 1], ':');
            if let Some(TokenTree::Group(g)) = tokens.get(i + 1) {
                if not_path && g.delimiter() == Delimiter::Parenthesis {
                    let binding = format!("__adars_old_{}", olds.len());
                    let inner = replace_old(g.stream(), olds);
                    olds.push((binding.clone(), inner));
                    out.push(TokenTree::Ident(Ident::new(&binding, Span::call_site())));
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
    stream(out)
}

/// Rename `result` to [`RET`] in a postcondition. A field `.result` or a
/// path segment `::result` is left alone.
fn rename_result(ts: TokenStream) -> TokenStream {
    let mut prev: Option<TokenTree> = None;
    let mut out = Tokens::new();
    for tt in ts {
        let new = match &tt {
            TokenTree::Ident(i)
                if i.to_string() == "result"
                    && !matches!(&prev, Some(TokenTree::Punct(p)) if p.as_char() == '.' || p.as_char() == ':') =>
            {
                TokenTree::Ident(Ident::new(RET, Span::call_site()))
            }
            TokenTree::Group(g) => {
                let mut ng = Group::new(g.delimiter(), rename_result(g.stream()));
                ng.set_span(g.span());
                TokenTree::Group(ng)
            }
            other => other.clone(),
        };
        prev = Some(tt);
        out.push(new);
    }
    stream(out)
}

/// The simple identifiers a parameter list binds: `x` in `x: u8` and
/// `mut x: u8`. `self` and destructuring patterns are skipped.
fn param_idents(params: &Group) -> Vec<Ident> {
    let mut out = Vec::new();
    let mut angles = Angles {
        depth: 0,
        prev_dash: false,
    };
    let mut seg: Tokens = Vec::new();
    let mut flush = |seg: &mut Tokens| {
        // Skip parameter attributes: `#[allow(unused)] x: u8`.
        let mut at = 0;
        while at + 1 < seg.len()
            && is_punct(&seg[at], '#')
            && matches!(&seg[at + 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket)
        {
            at += 2;
        }
        let mut pat = seg[at..].iter();
        let mut first = pat.next();
        if matches!(first, Some(TokenTree::Ident(i)) if i.to_string() == "mut") {
            first = pat.next();
        }
        if let (Some(TokenTree::Ident(id)), Some(TokenTree::Punct(colon))) = (first, pat.next()) {
            if colon.as_char() == ':'
                && colon.spacing() == Spacing::Alone
                && id.to_string() != "self"
            {
                out.push(id.clone());
            }
        }
        seg.clear();
    };
    for tt in params.stream() {
        angles.step(&tt);
        if angles.depth == 0 && is_punct(&tt, ',') {
            flush(&mut seg);
        } else {
            seg.push(tt);
        }
    }
    flush(&mut seg);
    out
}

/// Whether `name` occurs as an identifier anywhere in `ts`.
fn mentions(ts: &TokenStream, name: &str) -> bool {
    ts.clone().into_iter().any(|tt| match tt {
        TokenTree::Ident(i) => i.to_string() == name,
        TokenTree::Group(g) => mentions(&g.stream(), name),
        _ => false,
    })
}

/// Split a body into its leading inner attributes (`#![...]`) and the rest.
fn split_inner_attrs(body: &Group) -> (TokenStream, TokenStream) {
    let tokens: Tokens = body.stream().into_iter().collect();
    let mut at = 0;
    while at + 2 < tokens.len()
        && is_punct(&tokens[at], '#')
        && is_punct(&tokens[at + 1], '!')
        && matches!(&tokens[at + 2], TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket)
    {
        at += 3;
    }
    (
        stream(tokens[..at].iter().cloned()),
        stream(tokens[at..].iter().cloned()),
    )
}

// ---------------------------------------------------------------- generation

fn check_code(check: &Check) -> TokenStream {
    q(
        "if !(__S0) { ::core::panic!(\"{}\", __S1); }",
        &[check.cond.clone(), check.msg.clone()],
    )
}

fn returns_mut_ref(ret: &[TokenTree]) -> bool {
    ret.windows(2)
        .any(|w| is_punct(&w[0], '&') && is_ident(&w[1], "mut"))
}

/// Whether every use of `result` in `ts` is followed by `.` or `[`, so a
/// reference to the result serves as well as the value.
fn result_only_projected(ts: &TokenStream) -> bool {
    let tokens: Tokens = ts.clone().into_iter().collect();
    tokens.iter().enumerate().all(|(i, t)| match t {
        TokenTree::Ident(id) if id.to_string() == RET => match tokens.get(i + 1) {
            Some(n) if is_punct(n, '.') => true,
            Some(TokenTree::Group(g)) => g.delimiter() == Delimiter::Bracket,
            _ => false,
        },
        TokenTree::Group(g) => result_only_projected(&g.stream()),
        _ => true,
    })
}

/// The contracts as Kani function contracts, under `cfg(kani)`, so
/// `#[kani::proof_for_contract(f)]` proves them for every input. `old(..)`
/// is shared syntax.
///
/// All postconditions go into one `ensures`: Kani 0.68 rejects several
/// `ensures` on one function when one of them uses `old`. Kani passes
/// `&Result`. `result` is bound to that reference when every condition only
/// projects it (`result.x`, `result[i]`), and to a clone otherwise.
/// `ref_posts` are always written to work on a reference. Postconditions
/// are skipped for `async`, `const`, and `&mut` or `impl Trait` results.
fn kani_attrs(
    f: &FnItem,
    requires: &[TokenStream],
    posts: &[TokenStream],
    ref_posts: &[TokenStream],
) -> TokenStream {
    if !KANI {
        return TokenStream::new();
    }
    let mut out = TokenStream::new();
    for r in requires {
        out.extend(q(
            "#[cfg_attr(kani, kani::requires(__S0))]",
            std::slice::from_ref(r),
        ));
    }
    let ensurable = !f.is_async
        && !f.is_const
        && !f
            .ret
            .as_ref()
            .is_some_and(|r| returns_mut_ref(r) || r.iter().any(|t| is_ident(t, "impl")));
    if ensurable && (!posts.is_empty() || !ref_posts.is_empty()) {
        let binding = if posts.iter().all(result_only_projected) {
            "let __adars_ret = __adars_result;"
        } else {
            "let __adars_ret = ::core::clone::Clone::clone(__adars_result);"
        };
        let mut conj = q("true", &[]);
        for p in posts.iter().chain(ref_posts) {
            conj = q("__S0 && (__S1)", &[conj, p.clone()]);
        }
        out.extend(q(
            &format!(
                "#[cfg_attr(kani, kani::ensures(|__adars_result| {{ \
                 #[allow(unused_variables)] {binding} __S0 }}))]"
            ),
            &[conj],
        ));
    }
    out
}

/// Rebuild the function with its checks: preconditions, `old` captures, the
/// body run in a call-once closure (so `return` and `?` keep working), then
/// postconditions on `result`. `attrs` go after every attribute already
/// there, right before the visibility and `fn`: Kani's contract macros
/// expect a function's contract attributes to be adjacent.
fn wrap(
    f: FnItem,
    pres: &[Check],
    posts: &[Check],
    attrs: TokenStream,
) -> Result<TokenStream, String> {
    let (inner_attrs, body) = split_inner_attrs(&f.body);
    let mut code = inner_attrs;
    for p in pres {
        code.extend(check_code(p));
    }
    let body = stream([TokenTree::Group(Group::new(Delimiter::Brace, body))]);

    if posts.is_empty() {
        code.extend(body);
    } else {
        if f.is_const {
            return Err(format!("#[post] is not supported on const fn `{}`", f.name));
        }
        let mut olds = Vec::new();
        let conds: Vec<TokenStream> = posts
            .iter()
            .map(|p| replace_old(p.cond.clone(), &mut olds))
            .collect();
        for (binding, expr) in &olds {
            code.extend(q(
                &format!("let {binding} = ::core::clone::Clone::clone(&(__S0));"),
                std::slice::from_ref(expr),
            ));
        }
        // `impl Trait` cannot be written as a closure's return type, so leave
        // it to inference there. An `async fn` runs its body as an async
        // block instead, which, like the closure, keeps `return` and `?`
        // local and captures what it uses as a closure would.
        match &f.ret {
            _ if f.is_async => {
                let ret = match &f.ret {
                    Some(ret) if !ret.iter().any(|t| is_ident(t, "impl")) => {
                        stream(ret.iter().cloned())
                    }
                    Some(_) => q("_", &[]),
                    None => q("()", &[]),
                };
                code.extend(q(
                    "#[allow(unused_mut)] let mut __adars_ret = ::adars::__private::output::<__S0, _>(async __S1).await;",
                    &[ret, body],
                ))
            }
            Some(ret) if !ret.iter().any(|t| is_ident(t, "impl")) => code.extend(q(
                "#[allow(unused_mut)] let mut __adars_ret = ::adars::__private::call_once(|| -> __S0 __S1);",
                &[stream(ret.iter().cloned()), body],
            )),
            _ => code.extend(q("#[allow(unused_mut)] let mut __adars_ret = ::adars::__private::call_once(|| __S0);", &[body])),
        }
        for (cond, p) in conds.into_iter().zip(posts) {
            code.extend(check_code(&Check {
                cond,
                msg: p.msg.clone(),
            }));
        }
        code.extend(q(RET, &[]));
    }

    let mut head = f.head;
    let mut at = 0;
    while at + 1 < head.len()
        && is_punct(&head[at], '#')
        && matches!(head[at + 1], TokenTree::Group(_))
    {
        at += 2;
    }
    head.splice(at..at, attrs);
    head.push(TokenTree::Group(Group::new(Delimiter::Brace, code)));
    Ok(stream(head))
}

/// Expand `#[pre(..)]` or `#[post(..)]` together with any sibling contract
/// attributes on the same function.
pub fn expand_fn(kind: Kind, args: TokenStream, item: TokenStream) -> Result<TokenStream, String> {
    if is_consumed(&args) {
        return Ok(item);
    }
    let (f, siblings) = split_fn(item, true)?;
    let has_post = kind == Kind::Post || siblings.iter().any(|(k, _)| *k == Kind::Post);
    if has_post
        && param_idents(&f.params)
            .iter()
            .any(|i| i.to_string() == "result")
    {
        return Err(format!(
            "`{}` has a parameter named `result`, which a postcondition cannot tell apart from the \
             return value; rename the parameter",
            f.name
        ));
    }
    if IGNORE {
        // The conditions are not compiled, so a parameter used only in a
        // contract would warn as unused. Mark exactly those as used.
        let conds: Vec<&TokenStream> = std::iter::once(&args)
            .chain(siblings.iter().map(|(_, a)| a))
            .collect();
        let (inner_attrs, rest) = split_inner_attrs(&f.body);
        let mut body: Tokens = inner_attrs.into_iter().collect();
        for id in param_idents(&f.params) {
            if conds.iter().any(|c| mentions(c, &id.to_string())) {
                body.extend(q("let _ = &__S0;", &[stream([TokenTree::Ident(id)])]));
            }
        }
        body.extend(rest);
        let mut g = Group::new(Delimiter::Brace, stream(body));
        g.set_span(f.body.span());
        let mut out = f.head;
        out.push(TokenTree::Group(g));
        return Ok(stream(out));
    }
    let (mut pres, mut posts) = (Vec::new(), Vec::new());
    let (mut kani_requires, mut kani_ensures) = (Vec::new(), Vec::new());
    for (k, a) in std::iter::once((kind, args)).chain(siblings) {
        match k {
            Kind::Pre | Kind::Post => {
                let mut c = split_check(a, k, &f.name)?;
                if k == Kind::Pre {
                    pres.push(c)
                } else {
                    c.cond = rename_result(c.cond);
                    posts.push(c)
                }
            }
            Kind::KaniRequires => kani_requires.push(a),
            Kind::KaniEnsures => kani_ensures.push(a),
        }
    }
    let mut requires: Vec<TokenStream> = pres.iter().map(|c| c.cond.clone()).collect();
    requires.extend(kani_requires);
    let post_conds: Vec<TokenStream> = posts.iter().map(|c| c.cond.clone()).collect();
    let attrs = kani_attrs(&f, &requires, &post_conds, &kani_ensures);
    wrap(f, &pres, &posts, attrs)
}

// ---------------------------------------------------------------- invariant

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Receiver {
    None,
    Ref,
    RefMut,
    Value,
}

fn receiver(params: &Group) -> Receiver {
    let tokens: Tokens = params.stream().into_iter().collect();
    let first: Tokens = tokens
        .into_iter()
        .take_while(|t| !is_punct(t, ','))
        .collect();
    if !first.iter().any(|t| is_ident(t, "self")) {
        return Receiver::None;
    }
    // `&self`, `&'a self`, `self: &Self`: shared. `&mut self`, `self: &mut
    // Self`: exclusive. `self`, `mut self`, `self: Box<Self>`: consumed.
    match first.iter().position(|t| is_punct(t, '&')) {
        Some(p) if first[p..].iter().any(|t| is_ident(t, "mut")) => Receiver::RefMut,
        Some(_) => Receiver::Ref,
        None => Receiver::Value,
    }
}

/// Split the items of an impl block. An item ends at a top-level `;`, or at
/// a brace group outside any `<..>` once the item has a `fn name` (its body)
/// or a `!` (a macro call).
fn split_items(body: TokenStream) -> Vec<Tokens> {
    let mut items = Vec::new();
    let mut cur = Tokens::new();
    let mut angles = Angles::default();
    let mut prev_hash = false;
    for tt in body {
        let ends = match &tt {
            TokenTree::Punct(p) => p.as_char() == ';',
            TokenTree::Group(g) => {
                g.delimiter() == Delimiter::Brace
                    && angles.depth == 0
                    && !prev_hash
                    && ((0..cur.len()).any(|i| is_fn_keyword(&cur, i))
                        || cur.iter().any(|t| is_punct(t, '!')))
            }
            _ => false,
        };
        prev_hash = is_punct(&tt, '#');
        angles.step(&tt);
        cur.push(tt);
        if ends {
            items.push(std::mem::take(&mut cur));
            angles = Angles::default();
        }
    }
    if !cur.is_empty() {
        items.push(cur);
    }
    items
}

/// Standard library types that hold a mutable borrow, often written without
/// a lifetime (`IterMut<T>`). A `&mut self` method returning one is not
/// checked: the check would need `self` while the result still borrows it.
/// Other such types fail to compile (E0501) until the method is marked
/// `#[skip_invariant]`.
const BORROWING_TYPES: &[&str] = &[
    "IterMut",
    "ValuesMut",
    "Drain",
    "DrainFilter",
    "ExtractIf",
    "Entry",
    "OccupiedEntry",
    "VacantEntry",
    "RefMut",
    "MutexGuard",
    "RwLockWriteGuard",
    "PeekMut",
    "ChunksMut",
    "ChunksExactMut",
    "SplitMut",
    "WindowsMut",
    "Splice",
];

/// What a constructor-like function returns, for checking its result.
enum Returns {
    Other,
    SelfValue,
    OptionSelf,
    ResultSelf,
}

/// Whether `ty` names the implementing type: `Self`, `Name`, `Name<..>` or
/// a path ending in one of those.
fn is_self_type(ty: &[TokenTree], self_name: &str) -> bool {
    let mut angles = Angles::default();
    let mut last = None;
    for t in ty {
        if angles.depth == 0 {
            match t {
                TokenTree::Ident(i) => last = Some(i.to_string()),
                TokenTree::Punct(p) if matches!(p.as_char(), ':' | '<' | '>') => {}
                _ => return false,
            }
        }
        angles.step(t);
    }
    matches!(last.as_deref(), Some(n) if n == "Self" || n == self_name)
}

fn classify_return(ret: Option<&[TokenTree]>, self_name: &str) -> Returns {
    let Some(ret) = ret else {
        return Returns::Other;
    };
    if is_self_type(ret, self_name) {
        return Returns::SelfValue;
    }
    // `Option<X>` / `Result<X, E>`, possibly path-qualified.
    let Some(lt) = ret.iter().position(|t| is_punct(t, '<')) else {
        return Returns::Other;
    };
    let Some(outer) = ret[..lt].iter().rev().find_map(|t| match t {
        TokenTree::Ident(i) => Some(i.to_string()),
        _ => None,
    }) else {
        return Returns::Other;
    };
    let mut angles = Angles::default();
    let mut inner_end = ret.len();
    for (i, t) in ret.iter().enumerate().skip(lt) {
        angles.step(t);
        if (angles.depth == 1 && is_punct(t, ',')) || angles.depth == 0 {
            inner_end = i;
            break;
        }
    }
    if inner_end <= lt + 1 || !is_self_type(&ret[lt + 1..inner_end], self_name) {
        return Returns::Other;
    }
    match outer.as_str() {
        "Option" => Returns::OptionSelf,
        "Result" => Returns::ResultSelf,
        _ => Returns::Other,
    }
}

/// Expand `#[invariant(..)]` on an inherent impl block. The invariant is
/// checked on exit from every `pub` method that borrows `self` (unless its
/// result may borrow `self` mutably), and on the result of every `pub`
/// function returning `Self`, `Option<Self>` or `Result<Self, E>`. As in
/// Ada, private helpers may break it temporarily. `#[skip_invariant]` opts a
/// method out; `const` and `async` methods are not checked.
pub fn expand_invariant(args: TokenStream, item: TokenStream) -> Result<TokenStream, String> {
    let mut tokens: Tokens = item.into_iter().collect();
    let body = match tokens.pop() {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => g,
        _ => return Err("#[invariant] must be placed on an impl block".into()),
    };
    if !tokens.iter().any(|t| is_ident(t, "impl")) {
        return Err("#[invariant] must be placed on an impl block".into());
    }
    // The type name: the last top-level identifier in the header before any
    // `where`, outside the `impl<..>` parameters.
    let self_name = {
        let mut angles = Angles::default();
        let mut name = String::new();
        for t in &tokens {
            if angles.depth == 0 {
                if is_ident(t, "where") {
                    break;
                }
                if is_ident(t, "for") {
                    return Err(
                        "#[invariant] goes on an inherent impl block, not a trait impl".into(),
                    );
                }
                if let TokenTree::Ident(i) = t {
                    let s = i.to_string();
                    if s != "impl" && s != "unsafe" {
                        name = s;
                    }
                }
            }
            angles.step(t);
        }
        name
    };

    if args.is_empty() {
        return Err("#[invariant] needs a condition".into());
    }
    let text = pretty(&args);
    // Named after the whole block, not just the condition: two impl blocks
    // of one type may share an invariant, and each defines its own method.
    let block_text = format!(
        "{text} {} {}",
        stream(tokens.iter().cloned()),
        body.stream()
    );
    let check_fn = format!("__adars_invariant_{:x}", fnv(&block_text));

    let mut new_body = Tokens::new();
    for item in split_items(body.stream()) {
        let fn_pos = (0..item.len()).find(|&i| is_fn_keyword(&item, i));
        let is_pub_fn = fn_pos.is_some_and(|p| item[..p].iter().any(|t| is_ident(t, "pub")))
            && matches!(item.last(), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace);
        if !is_pub_fn {
            new_body.extend(item);
            continue;
        }
        let (item, skip) = strip_skip_attr(item);
        if IGNORE || skip {
            new_body.extend(item);
            continue;
        }
        let (mut f, siblings) = split_fn(stream(item.clone()), true)?;
        if f.is_const || f.is_async {
            new_body.extend(item);
            continue;
        }
        // Keep sibling contracts as they are: they expand on their own later.
        f.head = item[..item.len() - 1].to_vec();
        let has_siblings = !siblings.is_empty();

        let recv = receiver(&f.params);
        let may_borrow_mut = recv == Receiver::RefMut
            && f.ret.as_ref().is_some_and(|r| {
                r.iter().any(|t| {
                    is_punct(t, '&')
                        || is_punct(t, '\'')
                        || is_ident(t, "impl")
                        || matches!(t, TokenTree::Ident(i) if BORROWING_TYPES.contains(&i.to_string().as_str()))
                })
            });
        let returns = classify_return(f.ret.as_deref(), &self_name);

        // The run-time check and the Kani exit condition.
        let renamed = rename_self(args.clone(), "__adars_r");
        let (runtime, kani_exit) = match (recv, &returns) {
            (Receiver::Ref | Receiver::RefMut, _) if !may_borrow_mut => {
                (q(&format!("self.{check_fn}()"), &[]), args.clone())
            }
            (_, Returns::SelfValue) => (
                q(&format!("__adars_ret.{check_fn}()"), &[]),
                q("{ let __adars_r = &__adars_ret; __S0 }", &[renamed]),
            ),
            (_, Returns::OptionSelf) => (
                q(
                    &format!(
                        "match &__adars_ret {{ ::core::option::Option::Some(r) => r.{check_fn}(), _ => true }}"
                    ),
                    &[],
                ),
                q(
                    "match &__adars_ret { ::core::option::Option::Some(__adars_r) => __S0, _ => true }",
                    &[renamed],
                ),
            ),
            (_, Returns::ResultSelf) => (
                q(
                    &format!(
                        "match &__adars_ret {{ ::core::result::Result::Ok(r) => r.{check_fn}(), _ => true }}"
                    ),
                    &[],
                ),
                q(
                    "match &__adars_ret { ::core::result::Result::Ok(__adars_r) => __S0, _ => true }",
                    &[renamed],
                ),
            ),
            _ => {
                new_body.extend(item);
                continue;
            }
        };
        let msg = str_lit(&format!(
            "type invariant of `{self_name}` violated on exit from `{}`: {text}",
            f.name
        ));

        // Under Kani the invariant is assumed on entry, as Ada does, whenever
        // there is a `self`, and proved on exit. The expression is inlined
        // rather than calling the check method: a closure reading fields
        // captures only those fields, which Kani needs.
        let entry: Vec<TokenStream> = match recv {
            Receiver::None => Vec::new(),
            _ => vec![args.clone()],
        };
        let attrs = if !KANI {
            TokenStream::new()
        } else if has_siblings {
            // The sibling #[pre]/#[post] expansion merges these into its own
            // single `ensures`.
            let mut a = TokenStream::new();
            for e in &entry {
                a.extend(q(
                    "#[::adars::__kani_requires(__S0)]",
                    std::slice::from_ref(e),
                ));
            }
            a.extend(q("#[::adars::__kani_ensures(__S0)]", &[kani_exit]));
            a
        } else {
            kani_attrs(&f, &entry, &[], &[kani_exit])
        };
        new_body.extend(wrap(f, &[], &[Check { cond: runtime, msg }], attrs)?);
    }
    if !IGNORE {
        new_body.extend(q(
            &format!("#[doc(hidden)] #[allow(dead_code)] #[inline] fn {check_fn}(&self) -> bool {{ __S0 }}"),
            &[args],
        ));
    }

    tokens.push(TokenTree::Group(Group::new(
        Delimiter::Brace,
        stream(new_body),
    )));
    Ok(stream(tokens))
}

/// Remove a `#[skip_invariant]` / `#[adars::skip_invariant]` attribute and
/// report whether there was one.
fn strip_skip_attr(item: Tokens) -> (Tokens, bool) {
    let mut out = Tokens::new();
    let mut skip = false;
    let mut iter = item.into_iter().peekable();
    while let Some(tt) = iter.next() {
        if is_punct(&tt, '#') {
            if let Some(TokenTree::Group(g)) = iter.peek() {
                let idents: Vec<String> = g
                    .stream()
                    .into_iter()
                    .filter_map(|t| match t {
                        TokenTree::Ident(i) => Some(i.to_string()),
                        _ => None,
                    })
                    .collect();
                let has_args = g
                    .stream()
                    .into_iter()
                    .any(|t| matches!(t, TokenTree::Group(_)));
                if g.delimiter() == Delimiter::Bracket
                    && !has_args
                    && matches!(idents.as_slice(), [s] | [_, s] if s == "skip_invariant")
                    && (idents.len() == 1 || idents[0] == "adars")
                {
                    skip = true;
                    iter.next();
                    continue;
                }
            }
        }
        out.push(tt);
    }
    (out, skip)
}

/// Replace every `self` in `ts` with the identifier `to`.
fn rename_self(ts: TokenStream, to: &str) -> TokenStream {
    ts.into_iter()
        .map(|tt| match tt {
            TokenTree::Ident(i) if i.to_string() == "self" => {
                TokenTree::Ident(Ident::new(to, i.span()))
            }
            TokenTree::Group(g) => {
                let mut ng = Group::new(g.delimiter(), rename_self(g.stream(), to));
                ng.set_span(g.span());
                TokenTree::Group(ng)
            }
            other => other,
        })
        .collect()
}
