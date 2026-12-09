//! `#[layout(uN)]`: Ada's record representation clause.

use proc_macro::{Delimiter, Group, Spacing, TokenStream, TokenTree};

struct Field {
    /// The field's tokens with its `#[bits]` attribute removed.
    tokens: Vec<TokenTree>,
    name: String,
    ty: TokenStream,
    lo: u32,
    hi: u32,
}

fn is_punct(tt: &TokenTree, c: char) -> bool {
    matches!(tt, TokenTree::Punct(p) if p.as_char() == c)
}

/// `n`, `lo..=hi` or `lo..hi`, as an inclusive bit range.
fn parse_bits(args: &TokenStream, field: &str) -> Result<(u32, u32), String> {
    let text: String = args
        .to_string()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let num = |s: &str| {
        s.parse::<u32>().map_err(|_| {
            format!("field `{field}`: #[bits] takes `n`, `lo..=hi` or `lo..hi`, not `{text}`")
        })
    };
    if let Some((lo, hi)) = text.split_once("..=") {
        Ok((num(lo)?, num(hi)?))
    } else if let Some((lo, hi)) = text.split_once("..") {
        let hi = num(hi)?;
        if hi == 0 {
            return Err(format!("field `{field}`: empty bit range `{text}`"));
        }
        Ok((num(lo)?, hi - 1))
    } else {
        let n = num(&text)?;
        Ok((n, n))
    }
}

/// Split a struct body at top-level commas. Commas inside `<..>` belong to a
/// type; a `>` ending a `->` arrow does not close a bracket.
fn split_fields(body: TokenStream) -> Vec<Vec<TokenTree>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    let mut depth = 0i32;
    let mut prev_dash = false;
    for tt in body {
        match &tt {
            TokenTree::Punct(p) if p.as_char() == '<' => depth += 1,
            TokenTree::Punct(p) if p.as_char() == '>' && !prev_dash => depth -= 1,
            TokenTree::Punct(p) if p.as_char() == ',' && depth == 0 => {
                out.push(std::mem::take(&mut cur));
                prev_dash = false;
                continue;
            }
            _ => {}
        }
        prev_dash = matches!(&tt, TokenTree::Punct(p) if p.as_char() == '-' && p.spacing() == Spacing::Joint);
        cur.push(tt);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_field(chunk: Vec<TokenTree>) -> Result<Field, String> {
    let mut tokens = Vec::new();
    let mut bits = None;
    let mut iter = chunk.into_iter().peekable();
    while let Some(tt) = iter.next() {
        if is_punct(&tt, '#') {
            if let Some(TokenTree::Group(g)) = iter.peek() {
                let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                if let [TokenTree::Ident(id), TokenTree::Group(args)] = inner.as_slice() {
                    if id.to_string() == "bits" && args.delimiter() == Delimiter::Parenthesis {
                        bits = Some(args.stream());
                        iter.next();
                        continue;
                    }
                }
            }
        }
        tokens.push(tt);
    }

    // `name: Type`: the first lone `:` (not part of `::`).
    let colon = tokens
        .iter()
        .enumerate()
        .position(|(i, t)| {
            matches!(t, TokenTree::Punct(p) if p.as_char() == ':' && p.spacing() == Spacing::Alone)
                && !(i > 0 && is_punct(&tokens[i - 1], ':'))
        })
        .ok_or("#[layout] needs a struct with named fields")?;
    let name = match colon.checked_sub(1).map(|i| &tokens[i]) {
        Some(TokenTree::Ident(id)) => id.to_string(),
        _ => return Err("#[layout] needs a struct with named fields".into()),
    };
    let ty: TokenStream = tokens[colon + 1..].iter().cloned().collect();
    let bits = bits.ok_or(format!("field `{name}` needs a #[bits(..)] position"))?;
    let (lo, hi) = parse_bits(&bits, &name)?;
    if lo > hi {
        return Err(format!("field `{name}`: bit range is reversed"));
    }
    Ok(Field {
        tokens,
        name,
        ty,
        lo,
        hi,
    })
}

pub fn expand(args: TokenStream, item: TokenStream) -> Result<TokenStream, String> {
    let storage = args.to_string().trim().to_string();
    let width: u32 = match storage.as_str() {
        "u8" => 8,
        "u16" => 16,
        "u32" => 32,
        "u64" => 64,
        _ => return Err("#[layout] takes the storage word: u8, u16, u32 or u64".into()),
    };

    let mut tokens: Vec<TokenTree> = item.into_iter().collect();
    let body = match tokens.pop() {
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => g,
        _ => return Err("#[layout] needs a struct with named fields".into()),
    };
    let struct_pos = tokens
        .iter()
        .position(|t| matches!(t, TokenTree::Ident(i) if i.to_string() == "struct"))
        .ok_or("#[layout] goes on a struct")?;
    let name = match tokens.get(struct_pos + 1) {
        Some(TokenTree::Ident(id)) => id.to_string(),
        _ => return Err("expected a struct name".into()),
    };
    if tokens.len() > struct_pos + 2 {
        return Err("#[layout] does not support generic structs".into());
    }

    let fields = split_fields(body.stream())
        .into_iter()
        .map(parse_field)
        .collect::<Result<Vec<_>, _>>()?;

    for (i, a) in fields.iter().enumerate() {
        if a.hi >= width {
            return Err(format!(
                "field `{}`: bits {}..={} do not fit in {storage}",
                a.name, a.lo, a.hi
            ));
        }
        for b in &fields[..i] {
            if a.lo <= b.hi && b.lo <= a.hi {
                return Err(format!("fields `{}` and `{}` overlap", b.name, a.name));
            }
        }
    }

    // The struct itself, with `#[bits]` removed.
    let mut new_body = Vec::new();
    for f in &fields {
        new_body.extend(f.tokens.iter().cloned());
        new_body.extend(",".parse::<TokenStream>().unwrap());
    }
    tokens.push(TokenTree::Group(Group::new(
        Delimiter::Brace,
        new_body.into_iter().collect(),
    )));
    let mut out: TokenStream = tokens.into_iter().collect();

    let bytes = width / 8;
    let mut asserts = String::new();
    let mut encode = String::new();
    let mut decode = String::new();
    let mut doc = format!(
        "Representation clause of `{name}` in a `{storage}`:\n\n| field | bits |\n|---|---|\n"
    );
    // Field types are spliced in as tokens (`__S<i>`), never re-parsed text.
    let slots: Vec<TokenStream> = fields.iter().map(|f| f.ty.clone()).collect();
    for (i, f) in fields.iter().enumerate() {
        let (fname, lo, hi) = (&f.name, f.lo, f.hi);
        let ty = format!("__S{i}");
        let w = hi - lo + 1;
        asserts.push_str(&format!(
            "::core::assert!(<{ty} as ::adars::BitField>::BITS <= {w}, {msg:?});",
            msg = format!("layout of `{name}`: field `{fname}` needs more than its {w} bits")
        ));
        encode.push_str(&format!(
            "raw |= (::adars::BitField::to_raw(self.{fname}) & ::adars::layout::__mask({w})) << {lo};"
        ));
        decode.push_str(&format!(
            "{fname}: {{
                let bits = (raw >> {lo}) & ::adars::layout::__mask({w});
                match <{ty} as ::adars::BitField>::from_raw(bits) {{
                    ::core::option::Option::Some(v) => v,
                    ::core::option::Option::None => return ::core::result::Result::Err(
                        ::adars::LayoutError {{ record: {name:?}, field: {fname:?}, raw: bits }}),
                }}
            }},"
        ));
        doc.push_str(&format!("| `{fname}` | {lo}..={hi} |\n"));
    }

    let generated = format!(
        "const _: () = {{ {asserts} }};

        #[doc = {doc:?}]
        impl {name} {{
            /// Encode into the storage word.
            pub fn to_bits(&self) -> {storage} {{
                let mut raw: u64 = 0;
                {encode}
                raw as {storage}
            }}

            /// Decode from the storage word, checking every field (Ada's
            /// `'Valid`). Bits outside every field are ignored.
            pub fn from_bits(raw: {storage}) -> ::core::result::Result<Self, ::adars::LayoutError> {{
                let raw = raw as u64;
                ::core::result::Result::Ok(Self {{ {decode} }})
            }}

            /// Encode as little-endian bytes.
            pub fn to_le_bytes(&self) -> [u8; {bytes}] {{
                self.to_bits().to_le_bytes()
            }}

            /// Encode as big-endian (network order) bytes.
            pub fn to_be_bytes(&self) -> [u8; {bytes}] {{
                self.to_bits().to_be_bytes()
            }}

            /// Decode from little-endian bytes, checking every field.
            pub fn from_le_bytes(bytes: [u8; {bytes}]) -> ::core::result::Result<Self, ::adars::LayoutError> {{
                Self::from_bits({storage}::from_le_bytes(bytes))
            }}

            /// Decode from big-endian (network order) bytes, checking every field.
            pub fn from_be_bytes(bytes: [u8; {bytes}]) -> ::core::result::Result<Self, ::adars::LayoutError> {{
                Self::from_bits({storage}::from_be_bytes(bytes))
            }}
        }}"
    );
    out.extend(crate::quote::q(&generated, &slots));
    Ok(out)
}
