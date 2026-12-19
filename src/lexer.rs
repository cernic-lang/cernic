use crate::{
    diagnostics::{Diagnostic, Phase},
    source::Span,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Amp,
    Pipe,
    Caret,
    Tilde,
    Const,
    ConstAssert,
    Mut,
    Drop,
    Ident,
    Integer,
    True,
    False,
    Fn,
    Struct,
    Move,
    Dot,
    Let,
    Var,
    Return,
    If,
    Else,
    While,
    Loop,
    Break,
    Continue,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Colon,
    Semi,
    Comma,
    Arrow,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Eq,
    EqEq,
    Ne,
    ShiftLeft,
    ShiftRight,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub span: Span,
}

pub fn lex(text: &str) -> Result<Vec<Token>, Diagnostic> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if text[i..].starts_with("//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if text[i..].starts_with("/*") {
            if let Some(end) = text[i + 2..].find("*/") {
                i += end + 4;
                continue;
            }
            return Err(Diagnostic::new(
                Phase::Lexical,
                Span::new(start, bytes.len()),
                "unterminated multiline comment",
            ));
        }
        let kind = if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            match &text[start..i] {
                "const" => Kind::Const,
                "const_assert" => Kind::ConstAssert,
                "fn" => Kind::Fn,
                "struct" => Kind::Struct,
                "move" => Kind::Move,
                "mut" => Kind::Mut,
                "drop" => Kind::Drop,
                "let" => Kind::Let,
                "var" => Kind::Var,
                "return" => Kind::Return,
                "if" => Kind::If,
                "else" => Kind::Else,
                "while" => Kind::While,
                "loop" => Kind::Loop,
                "break" => Kind::Break,
                "continue" => Kind::Continue,
                "true" => Kind::True,
                "false" => Kind::False,
                _ => Kind::Ident,
            }
        } else if bytes[i].is_ascii_digit() {
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            // A well-spelled excessive magnitude remains a semantic range error.
            // The decoder still checks the entire spelling after accumulation overflows.
            if let Err(crate::integer::LiteralError::InvalidSpelling(message)) =
                crate::integer::literal_magnitude(&text[start..i])
            {
                return Err(Diagnostic::new(
                    Phase::Lexical,
                    Span::new(start, i),
                    message,
                ));
            }
            Kind::Integer
        } else {
            let pair = [
                ("->", Kind::Arrow),
                ("==", Kind::EqEq),
                ("!=", Kind::Ne),
                ("<<", Kind::ShiftLeft),
                (">>", Kind::ShiftRight),
                ("<=", Kind::Le),
                (">=", Kind::Ge),
                ("&&", Kind::AndAnd),
                ("||", Kind::OrOr),
            ]
            .into_iter()
            .find(|(s, _)| text[i..].starts_with(s));
            if let Some((_, kind)) = pair {
                i += 2;
                kind
            } else {
                i += 1;
                match bytes[start] {
                    b'(' => Kind::LParen,
                    b')' => Kind::RParen,
                    b'[' => Kind::LBracket,
                    b']' => Kind::RBracket,
                    b'{' => Kind::LBrace,
                    b'}' => Kind::RBrace,
                    b':' => Kind::Colon,
                    b'.' => Kind::Dot,
                    b';' => Kind::Semi,
                    b',' => Kind::Comma,
                    b'+' => Kind::Plus,
                    b'-' => Kind::Minus,
                    b'*' => Kind::Star,
                    b'&' => Kind::Amp,
                    b'|' => Kind::Pipe,
                    b'^' => Kind::Caret,
                    b'~' => Kind::Tilde,
                    b'/' => Kind::Slash,
                    b'%' => Kind::Percent,
                    b'!' => Kind::Bang,
                    b'=' => Kind::Eq,
                    b'<' => Kind::Lt,
                    b'>' => Kind::Gt,
                    _ => {
                        let ch = text[start..].chars().next().unwrap_or('\0');
                        return Err(Diagnostic::new(
                            Phase::Lexical,
                            Span::new(start, start + ch.len_utf8()),
                            format!("unsupported character {ch:?}"),
                        ));
                    }
                }
            }
        };
        tokens.push(Token {
            kind,
            span: Span::new(start, i),
        });
    }
    tokens.push(Token {
        kind: Kind::Eof,
        span: Span::new(i, i),
    });
    Ok(tokens)
}
