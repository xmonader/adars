//! `loop_invariant!`, `loop_variant!` and `#[loops]`: Ada's
//! `pragma Loop_Invariant` and `pragma Loop_Variant`.
//!
//! `#[loops]` scans a function body for loops and rewrites the `loop_variant!`
//! statements inside them: a hidden local before the loop remembers the
//! previous measure. User tokens are spliced in, never printed and re-parsed.

use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

use crate::contracts::{is_ident, is_message_literal, is_punct, str_lit};
use crate::pretty::pretty;
use crate::quote::{q, stream};

/// `assertion-policy-ignore`: loop checks compile to nothing.
const IGNORE: bool = cfg!(feature = "assertion-policy-ignore");

/// With `kani-loops`, leading invariants of `while` and `loop` loops are also
/// emitted as Kani loop contracts, and variants are left to run time.
const KANI_LOOPS: bool = cfg!(feature = "kani-loops");

type Tokens = Vec<TokenTree>;

/// Split `cond` / `cond, "msg"` (or `measure` / `measure, "msg"`).
fn split_msg(args: Tokens) -> (Tokens, Option<TokenTree>) {
    let n = args.len();
    if n >= 2
        && is_punct(&args[n - 2], ',')
        && matches!(&args[n - 1], TokenTree::Literal(l) if is_message_literal(l))
    {
        (args[..n - 2].to_vec(), Some(args[n - 1].clone()))
    } else {
        (args, None)
    }
}

fn message(text: &str, msg: Option<TokenTree>) -> TokenStream {
    match msg {
        Some(m) => q(
            "::core::concat!(__S0, \" (\", __S1, \")\")",
            &[str_lit(text), stream([m])],
        ),
        None => str_lit(text),
    }
}

/// The invariant check for `loop_invariant!(args)`.
pub fn invariant_check(args: TokenStream, fname: Option<&str>) -> Result<TokenStream, String> {
    if IGNORE {
        return Ok(q("{}", &[]));
    }
    let (cond, msg) = split_msg(args.into_iter().collect());
    if cond.is_empty() {
        return Err("`loop_invariant!` needs a condition".into());
    }
    let cond = stream(cond);
    let shown = pretty(&cond);
    Ok(match fname {
        Some(f) => q(
            "{ if !(__S0) { ::core::panic!(\"{}\", __S1); } }",
            &[
                cond,
                message(&format!("loop invariant failed in `{f}`: {shown}"), msg),
            ],
        ),
        // Without `#[loops]` the function is unknown: name the module, as
        // `prove!` does.
        None => q(
            "{ if !(__S0) { ::core::panic!(\"loop invariant failed in `{}`: {}\", \
             ::core::module_path!(), __S1); } }",
            &[cond, message(&shown, msg)],
        ),
    })
}

pub fn variant_without_attribute() -> TokenStream {
    crate::quote::error(
        "`loop_variant!` remembers the previous iteration's value, so the enclosing function \
         needs the `#[adars::loops]` attribute",
    )
}

struct Cx<'a> {
    fname: &'a str,
    counter: usize,
}

/// One loop being rewritten.
#[derive(Default)]
struct Loop {
    /// The hidden variables, one per `loop_variant!` in its body.
    vars: Vec<String>,
    /// Whether the loop carries a Kani loop contract (`kani-loops`), which
    /// makes Kani start the body from arbitrary state.
    lifted: bool,
}

pub fn expand(args: TokenStream, item: TokenStream) -> Result<TokenStream, String> {
    if !args.is_empty() {
        return Err("`#[loops]` takes no arguments".into());
    }
    let mut tokens: Tokens = item.into_iter().collect();
    let body = match tokens.pop() {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => g,
        _ => return Err("`#[loops]` can only be attached to functions with a body".into()),
    };
    let at = tokens
        .iter()
        .position(|t| is_ident(t, "fn"))
        .ok_or("`#[loops]` can only be attached to functions")?;
    let fname = tokens
        .get(at + 1)
        .map(|t| t.to_string())
        .ok_or("expected a function name")?;
    let mut cx = Cx {
        fname: fname.trim_start_matches("r#"),
        counter: 0,
    };
    let stream_out = walk(body.stream().into_iter().collect(), &mut cx, None)?;
    let mut g = Group::new(Delimiter::Brace, stream(stream_out));
    g.set_span(body.span());
    tokens.push(TokenTree::Group(g));
    Ok(stream(tokens))
}

/// Whether a `{}` group after `prev` is the body of the loop header, as
/// opposed to a block inside its condition (`while match x { .. } {`).
fn is_header_block(prev: &TokenTree) -> bool {
    !matches!(prev, TokenTree::Ident(i) if matches!(
        i.to_string().as_str(),
        "match" | "if" | "else" | "unsafe" | "async" | "move" | "in" | "let"
    ))
}

fn walk(tokens: Tokens, cx: &mut Cx, mut cur: Option<&mut Loop>) -> Result<Tokens, String> {
    let mut out: Tokens = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let tt = &tokens[i];
        let next_is_bang = matches!(tokens.get(i + 1), Some(t) if is_punct(t, '!'));
        let call = match tokens.get(i + 2) {
            Some(TokenTree::Group(g)) if g.delimiter() != Delimiter::None => Some(g.clone()),
            _ => None,
        };
        // loop_invariant!(..) / loop_variant!(..), possibly path-qualified.
        if let (TokenTree::Ident(id), true, Some(g)) = (tt, next_is_bang, call.as_ref()) {
            let name = id.to_string();
            if name == "loop_invariant" || name == "loop_variant" {
                strip_path(&mut out);
                let args: Tokens = g.stream().into_iter().collect();
                let code = if name == "loop_invariant" {
                    invariant_check(stream(args), Some(cx.fname))?
                } else {
                    match cur.as_deref_mut() {
                        Some(vars) => variant_check(args, cx, vars)?,
                        None => crate::quote::error(
                            "`loop_variant!` must be inside a `while`, `loop` or `for` body",
                        ),
                    }
                };
                out.extend(code);
                i += 3;
                continue;
            }
        }
        // A loop.
        if let TokenTree::Ident(id) = tt {
            let kw = id.to_string();
            let is_loop = matches!(kw.as_str(), "while" | "loop" | "for")
                && !matches!(tokens.get(i + 1), Some(t) if is_punct(t, '<'))
                && !matches!(i.checked_sub(1).map(|p| &tokens[p]), Some(t) if is_punct(t, '.'));
            if is_loop {
                let body_at = (i + 1..tokens.len()).find(|&j| {
                    matches!(&tokens[j], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
                        && is_header_block(&tokens[j - 1])
                });
                if let Some(j) = body_at {
                    let TokenTree::Group(body) = &tokens[j] else {
                        unreachable!()
                    };
                    // `'label:` before the keyword belongs to the loop.
                    let mut label = Tokens::new();
                    let n = out.len();
                    if n >= 3
                        && is_punct(&out[n - 1], ':')
                        && matches!(&out[n - 2], TokenTree::Ident(_))
                        && is_punct(&out[n - 3], '\'')
                    {
                        label = out.split_off(n - 3);
                    }
                    let header = walk(tokens[i + 1..j].to_vec(), cx, cur.as_deref_mut())?;
                    let mut contract = None;
                    if KANI_LOOPS
                        && !IGNORE
                        && kw != "for"
                        && !header.iter().any(|t| is_ident(t, "let"))
                    {
                        let conds = leading_invariants(body.stream().into_iter().collect());
                        contract = conds
                            .into_iter()
                            .map(|c| q("(__S0)", &[c]))
                            .reduce(|a, b| q("__S0 && __S1", &[a, b]));
                    }
                    let mut lp = Loop {
                        vars: Vec::new(),
                        lifted: contract.is_some(),
                    };
                    let inner = walk(body.stream().into_iter().collect(), cx, Some(&mut lp))?;
                    let mut new_body = Group::new(Delimiter::Brace, stream(inner));
                    new_body.set_span(body.span());
                    let mut seg = Tokens::new();
                    if let Some(joined) = contract {
                        seg.extend(q(
                            "#[cfg_attr(kani, ::kani::loop_invariant(__S0))]",
                            &[joined],
                        ));
                    }
                    seg.extend(label);
                    seg.push(tokens[i].clone());
                    seg.extend(header);
                    seg.push(TokenTree::Group(new_body));
                    if lp.vars.is_empty() {
                        out.extend(seg);
                    } else {
                        let decls: String = lp
                            .vars
                            .iter()
                            .map(|v| {
                                format!(
                                    "#[allow(unused_assignments, unused_variables, unused_mut)] \
                                     let mut {v}: ::core::option::Option<_> = ::core::option::Option::None;"
                                )
                            })
                            .collect();
                        let mut block = Group::new(
                            Delimiter::Brace,
                            q(&format!("{decls} __S0"), &[stream(seg)]),
                        );
                        block.set_span(tokens[i].span());
                        out.push(TokenTree::Group(block));
                    }
                    i = j + 1;
                    continue;
                }
            }
        }
        match tt {
            TokenTree::Group(g) => {
                let inner = walk(g.stream().into_iter().collect(), cx, cur.as_deref_mut())?;
                let mut ng = Group::new(g.delimiter(), stream(inner));
                ng.set_span(g.span());
                out.push(TokenTree::Group(ng));
            }
            other => out.push(other.clone()),
        }
        i += 1;
    }
    Ok(out)
}

/// Drop a path prefix such as `adars::` or `::adars::` already pushed.
fn strip_path(out: &mut Tokens) {
    loop {
        let n = out.len();
        if n >= 2 && is_punct(&out[n - 1], ':') && is_punct(&out[n - 2], ':') {
            out.truncate(n - 2);
            if matches!(out.last(), Some(TokenTree::Ident(_))) {
                out.pop();
            }
        } else {
            break;
        }
    }
}

fn variant_check(args: Tokens, cx: &mut Cx, lp: &mut Loop) -> Result<TokenStream, String> {
    let (rest, msg) = split_msg(args);
    let (decreasing, measure) = match rest.split_first() {
        Some((TokenTree::Ident(id), m)) if id.to_string() == "decreases" => (true, m),
        Some((TokenTree::Ident(id), m)) if id.to_string() == "increases" => (false, m),
        _ => return Err("expected `loop_variant!(decreases EXPR)` or `(increases EXPR)`".into()),
    };
    if measure.is_empty() {
        return Err("`loop_variant!` needs a measure".into());
    }
    if IGNORE {
        return Ok(q("{}", &[]));
    }
    let measure = stream(measure.iter().cloned());
    let var = format!("__adars_variant_{}", cx.counter);
    cx.counter += 1;
    lp.vars.push(var.clone());
    let (op, word) = if decreasing {
        ("<", "decrease")
    } else {
        (">", "increase")
    };
    let text = format!(
        "loop variant failed in `{}`: {} did not strictly {word}",
        cx.fname,
        pretty(&measure)
    );
    let check = format!(
        "{{ let __adars_m = __S0;
           let __adars_p = {var}.replace(::core::clone::Clone::clone(&__adars_m));
           if let ::core::option::Option::Some(__adars_p) = __adars_p {{
               if !(__adars_m {op} __adars_p) {{ ::core::panic!(\"{{}}\", __S1); }}
           }} }}"
    );
    if !lp.lifted {
        return Ok(q(&check, &[measure, message(&text, msg)]));
    }
    // Kani's loop contracts replace the loop body's state with arbitrary
    // values, so the hidden previous measure would be arbitrary too: under
    // Kani the check is dropped, and a dead statement keeps the hidden
    // variable's type known.
    Ok(q(
        &format!(
            "#[cfg(not(kani))] {check}
             #[cfg(kani)] if false {{ let __adars_m = __S0;
                 {var} = ::core::option::Option::Some(::core::clone::Clone::clone(&__adars_m)); }}"
        ),
        &[measure, message(&text, msg)],
    ))
}

/// The conditions of the `loop_invariant!` statements that start a loop body.
fn leading_invariants(body: Tokens) -> Vec<TokenStream> {
    let mut conds = Vec::new();
    let mut i = 0;
    loop {
        // optional path prefix: `adars ::` / `:: adars ::`
        let mut j = i;
        while j + 2 < body.len() && is_punct(&body[j + 1], ':') && is_punct(&body[j + 2], ':') {
            j += 3;
        }
        let ok = matches!(body.get(j), Some(t) if is_ident(t, "loop_invariant"))
            && matches!(body.get(j + 1), Some(t) if is_punct(t, '!'))
            && matches!(body.get(j + 3), Some(t) if is_punct(t, ';'));
        let Some(TokenTree::Group(g)) = body.get(j + 2).filter(|_| ok) else {
            return conds;
        };
        let (cond, _) = split_msg(g.stream().into_iter().collect());
        conds.push(stream(cond));
        i = j + 4;
    }
}
