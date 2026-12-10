//! Print a contract's tokens as Rust source, for panic messages:
//! `!(self.open && self.moving)`, `s.parse::<i64>().is_ok()`, `-x <= y`.
//!
//! `TokenStream::to_string` puts a space between almost every pair of tokens
//! (`s . parse :: < i64 > ()`), and rewriting that text afterwards cannot
//! tell a unary `!` or `&` from a binary one. This printer walks the tokens
//! and decides spacing from what came before.

use proc_macro::{Delimiter, Spacing, TokenStream, TokenTree};

/// What the previous token was, which decides the space before the next.
#[derive(Clone, Copy, PartialEq)]
enum Prev {
    /// Start of the text or of a group: no space.
    Start,
    /// An identifier, literal, closing group, `?`: a following word needs
    /// a space, a following `(` or `[` does not.
    Word,
    /// A binary operator, already followed by a space.
    Op,
    /// A unary operator or `'`: the operand follows directly.
    Unary,
    /// `.` or `::`: the next token follows directly.
    Join,
    /// `,` or `;`: followed by a space.
    Comma,
}

pub fn pretty(ts: &TokenStream) -> String {
    let mut out = String::new();
    print_seq(ts.clone(), &mut out);
    out.trim().to_string()
}

fn print_seq(ts: TokenStream, out: &mut String) {
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let mut prev = Prev::Start;
    // Depth of `::<..>` generic arguments, inside which `<`, `>` hug.
    let mut turbofish = 0usize;
    // Inside `|args|` of a closure.
    let mut closure_args = false;
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            TokenTree::Ident(id) => {
                if matches!(prev, Prev::Word | Prev::Comma) {
                    out.push(' ');
                }
                out.push_str(&id.to_string());
                prev = Prev::Word;
            }
            TokenTree::Literal(l) => {
                if matches!(prev, Prev::Word | Prev::Comma) {
                    out.push(' ');
                }
                out.push_str(&l.to_string());
                prev = Prev::Word;
            }
            TokenTree::Group(g) => {
                let (open, close) = match g.delimiter() {
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::Brace => ("{ ", " }"),
                    Delimiter::None => ("", ""),
                };
                let call_or_index = prev == Prev::Word && g.delimiter() != Delimiter::Brace;
                if prev == Prev::Comma || (prev == Prev::Word && !call_or_index) {
                    out.push(' ');
                }
                out.push_str(open);
                print_seq(g.stream(), out);
                out.push_str(close);
                prev = Prev::Word;
            }
            TokenTree::Punct(_) => {
                // An operator is a run of joint punctuation: `&&`, `..=`, `::`.
                let mut op = String::new();
                while let Some(TokenTree::Punct(p)) = tokens.get(i) {
                    op.push(p.as_char());
                    i += 1;
                    if p.spacing() == Spacing::Alone || op == "'" {
                        break;
                    }
                    // `'` starts a lifetime: never part of a longer operator.
                    if matches!(tokens.get(i), Some(TokenTree::Punct(n)) if n.as_char() == '\'') {
                        break;
                    }
                }
                i -= 1;
                let operand_expected =
                    matches!(prev, Prev::Start | Prev::Op | Prev::Comma | Prev::Unary);
                match op.as_str() {
                    "." | "::" | ".." | "..=" => {
                        out.push_str(&op);
                        prev = Prev::Join;
                    }
                    "::<" => {
                        out.push_str("::<");
                        turbofish += 1;
                        prev = Prev::Start;
                    }
                    "<" if prev == Prev::Join || turbofish > 0 => {
                        out.push('<');
                        turbofish += 1;
                        prev = Prev::Start;
                    }
                    ">" | ">>" if turbofish > 0 => {
                        out.push_str(&op);
                        turbofish = turbofish.saturating_sub(op.len());
                        prev = Prev::Word;
                    }
                    "," | ";" => {
                        out.push_str(&op);
                        prev = Prev::Comma;
                    }
                    "?" => {
                        out.push('?');
                        prev = Prev::Word;
                    }
                    // A macro call: `matches!(..)`.
                    "!" if prev == Prev::Word => {
                        out.push('!');
                        prev = Prev::Unary;
                    }
                    "'" => {
                        if matches!(prev, Prev::Word | Prev::Comma) {
                            out.push(' ');
                        }
                        out.push('\'');
                        prev = Prev::Unary;
                    }
                    "|" | "||" if operand_expected && !closure_args => {
                        // A closure's parameter list: `|v| v > 0`, `|| x`.
                        if prev == Prev::Comma {
                            out.push(' ');
                        }
                        out.push_str(&op);
                        if op == "|" {
                            closure_args = true;
                            prev = Prev::Start;
                        } else {
                            out.push(' ');
                            prev = Prev::Op;
                        }
                    }
                    "|" if closure_args => {
                        out.push_str("| ");
                        closure_args = false;
                        prev = Prev::Op;
                    }
                    "!" | "-" | "*" | "&" | "&&" if operand_expected => {
                        if prev == Prev::Comma {
                            out.push(' ');
                        }
                        out.push_str(&op);
                        prev = Prev::Unary;
                    }
                    _ => {
                        if !out.ends_with(' ') && !out.is_empty() {
                            out.push(' ');
                        }
                        out.push_str(&op);
                        out.push(' ');
                        prev = Prev::Op;
                    }
                }
            }
        }
        i += 1;
    }
}
