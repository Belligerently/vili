//! Odin tokenizer with automatic semicolon insertion.
//!
//! The lexer covers the whole Odin token set (not just the M1 subset) so that
//! unsupported constructs are reported precisely by the parser instead of being
//! mis-tokenized. Semicolon insertion follows the official tokenizer
//! (src/tokenizer.cpp, `semicolon_check`): a newline after an identifier,
//! literal, `)`/`]`/`}`, `^`, `?`, `---`, `++`/`--`, `!` or the keywords
//! `break continue fallthrough return context typeid or_return or_break
//! or_continue` becomes a `;` token marked as a newline.

use crate::source::{Category, Diag, PResult, Span};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tok {
    Eof,
    Ident,
    Int,
    Float,
    Imag,
    Rune,
    Str,
    // Keywords
    Package,
    Import,
    Foreign,
    Proc,
    Return,
    If,
    Else,
    For,
    In,
    NotIn,
    Switch,
    Case,
    Fallthrough,
    Break,
    Continue,
    Defer,
    When,
    Struct,
    Enum,
    Union,
    Map,
    BitSet,
    BitField,
    Distinct,
    Using,
    Context,
    Cast,
    Transmute,
    AutoCast,
    OrElse,
    OrReturn,
    OrBreak,
    OrContinue,
    Where,
    Dynamic,
    Matrix,
    Typeid,
    Do,
    // Punctuation and operators
    Eq,
    Not,
    Hash,
    At,
    Dollar,
    Question,
    Caret,
    Add,
    Sub,
    Mul,
    Quo,
    Mod,
    ModMod,
    And,
    Or,
    Xor,
    AndNot,
    Shl,
    Shr,
    CmpAnd,
    CmpOr,
    AddEq,
    SubEq,
    MulEq,
    QuoEq,
    ModEq,
    ModModEq,
    AndEq,
    OrEq,
    XorEq,
    AndNotEq,
    ShlEq,
    ShrEq,
    CmpAndEq,
    CmpOrEq,
    ArrowRight,
    Uninit,
    Increment,
    Decrement,
    CmpEq,
    NotEq,
    Lt,
    Gt,
    LtEq,
    GtEq,
    OpenParen,
    CloseParen,
    OpenBracket,
    CloseBracket,
    OpenBrace,
    CloseBrace,
    Colon,
    Semicolon,
    Period,
    Comma,
    Ellipsis,
    RangeFull,
    RangeHalf,
    Backslash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: Tok,
    pub span: Span,
    /// For `Semicolon`: true if it was inserted for a newline (or end of file).
    pub newline: bool,
}

fn keyword(s: &str) -> Option<Tok> {
    Some(match s {
        "package" => Tok::Package,
        "import" => Tok::Import,
        "foreign" => Tok::Foreign,
        "proc" => Tok::Proc,
        "return" => Tok::Return,
        "if" => Tok::If,
        "else" => Tok::Else,
        "for" => Tok::For,
        "in" => Tok::In,
        "not_in" => Tok::NotIn,
        "switch" => Tok::Switch,
        "case" => Tok::Case,
        "fallthrough" => Tok::Fallthrough,
        "break" => Tok::Break,
        "continue" => Tok::Continue,
        "defer" => Tok::Defer,
        "when" => Tok::When,
        "struct" => Tok::Struct,
        "enum" => Tok::Enum,
        "union" => Tok::Union,
        "map" => Tok::Map,
        "bit_set" => Tok::BitSet,
        "bit_field" => Tok::BitField,
        "distinct" => Tok::Distinct,
        "using" => Tok::Using,
        "context" => Tok::Context,
        "cast" => Tok::Cast,
        "transmute" => Tok::Transmute,
        "auto_cast" => Tok::AutoCast,
        "or_else" => Tok::OrElse,
        "or_return" => Tok::OrReturn,
        "or_break" => Tok::OrBreak,
        "or_continue" => Tok::OrContinue,
        "where" => Tok::Where,
        "dynamic" => Tok::Dynamic,
        "matrix" => Tok::Matrix,
        "typeid" => Tok::Typeid,
        "do" => Tok::Do,
        _ => return None,
    })
}

fn inserts_semicolon(k: Tok) -> bool {
    matches!(
        k,
        Tok::Ident
            | Tok::Context
            | Tok::Typeid
            | Tok::Break
            | Tok::Continue
            | Tok::Fallthrough
            | Tok::Return
            | Tok::OrReturn
            | Tok::OrBreak
            | Tok::OrContinue
            | Tok::Int
            | Tok::Float
            | Tok::Imag
            | Tok::Rune
            | Tok::Str
            | Tok::Uninit
            | Tok::Question
            | Tok::Caret
            | Tok::CloseParen
            | Tok::CloseBracket
            | Tok::CloseBrace
            | Tok::Increment
            | Tok::Decrement
            | Tok::Not
    )
}

pub struct Lexer<'s> {
    src: &'s [u8],
    pos: usize,
    insert_semi: bool,
}

pub fn tokenize(src: &str) -> PResult<Vec<Token>> {
    let mut lx = Lexer { src: src.as_bytes(), pos: 0, insert_semi: false };
    let mut out = Vec::with_capacity(src.len() / 4);
    loop {
        let t = lx.next()?;
        out.push(t);
        if t.kind == Tok::Eof {
            return Ok(out);
        }
    }
}

impl Lexer<'_> {
    fn peek(&self, k: usize) -> u8 {
        *self.src.get(self.pos + k).unwrap_or(&0)
    }

    fn err(&self, lo: usize, msg: impl Into<String>) -> Diag {
        Diag::new(Span::new(lo, (lo + 1).min(self.src.len().max(lo))), Category::Syntax, msg)
    }

    fn newline_semi(&mut self, at: usize) -> Token {
        self.insert_semi = false;
        // At end of file the inserted semicolon is empty: its span must stay inside the source.
        Token { kind: Tok::Semicolon, span: Span::new(at, (at + 1).min(self.src.len())), newline: true }
    }

    fn next(&mut self) -> PResult<Token> {
        // Skip whitespace and comments; a newline (or comment containing one) may become ';'.
        loop {
            let c = self.peek(0);
            match c {
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'\n' => {
                    if self.insert_semi {
                        let at = self.pos;
                        self.pos += 1;
                        return Ok(self.newline_semi(at));
                    }
                    self.pos += 1;
                }
                b'/' if self.peek(1) == b'/' => {
                    while self.pos < self.src.len() && self.peek(0) != b'\n' {
                        self.pos += 1;
                    }
                }
                b'/' if self.peek(1) == b'*' => {
                    let start = self.pos;
                    self.pos += 2;
                    let mut depth = 1;
                    let mut saw_newline = false;
                    while depth > 0 {
                        if self.pos >= self.src.len() {
                            return Err(self.err(start, "comment not terminated"));
                        }
                        if self.peek(0) == b'/' && self.peek(1) == b'*' {
                            depth += 1;
                            self.pos += 2;
                        } else if self.peek(0) == b'*' && self.peek(1) == b'/' {
                            depth -= 1;
                            self.pos += 2;
                        } else {
                            saw_newline |= self.peek(0) == b'\n';
                            self.pos += 1;
                        }
                    }
                    if saw_newline && self.insert_semi {
                        return Ok(self.newline_semi(start));
                    }
                }
                _ => break,
            }
        }
        let start = self.pos;
        if self.pos >= self.src.len() {
            if self.insert_semi {
                return Ok(self.newline_semi(start));
            }
            return Ok(Token { kind: Tok::Eof, span: Span::new(start, start), newline: false });
        }
        let c = self.peek(0);
        let kind = if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 {
            while self.pos < self.src.len() {
                let d = self.peek(0);
                if d.is_ascii_alphanumeric() || d == b'_' || d >= 0x80 {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            let text = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| self.err(start, "invalid UTF-8 in identifier"))?;
            keyword(text).unwrap_or(Tok::Ident)
        } else if c.is_ascii_digit() || (c == b'.' && self.peek(1).is_ascii_digit()) {
            self.number()?
        } else if c == b'"' || c == b'`' {
            self.string(c)?;
            Tok::Str
        } else if c == b'\'' {
            self.pos += 1;
            loop {
                match self.peek(0) {
                    0 | b'\n' => return Err(self.err(start, "rune literal not terminated")),
                    b'\\' => self.pos += 2,
                    b'\'' => {
                        self.pos += 1;
                        break;
                    }
                    _ => self.pos += 1,
                }
            }
            Tok::Rune
        } else {
            self.operator()?
        };
        self.insert_semi = inserts_semicolon(kind);
        Ok(Token { kind, span: Span::new(start, self.pos), newline: false })
    }

    fn number(&mut self) -> PResult<Tok> {
        let start = self.pos;
        let mut is_float = false;
        if self.peek(0) == b'0' && matches!(self.peek(1), b'x' | b'b' | b'o' | b'd' | b'z' | b'h') {
            let base = self.peek(1);
            self.pos += 2;
            while self.peek(0).is_ascii_alphanumeric() || self.peek(0) == b'_' {
                self.pos += 1;
            }
            if base == b'h' {
                is_float = true;
            }
        } else {
            while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
                self.pos += 1;
            }
            // `1..<3`: a '.' followed by '.' is a range operator, not a fraction.
            if self.peek(0) == b'.' && self.peek(1) != b'.' {
                is_float = true;
                self.pos += 1;
                while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
                    self.pos += 1;
                }
            }
            if matches!(self.peek(0), b'e' | b'E') {
                let save = self.pos;
                self.pos += 1;
                if matches!(self.peek(0), b'+' | b'-') {
                    self.pos += 1;
                }
                if self.peek(0).is_ascii_digit() {
                    is_float = true;
                    while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
                        self.pos += 1;
                    }
                } else {
                    self.pos = save;
                }
            }
        }
        if matches!(self.peek(0), b'i' | b'j' | b'k') && !self.peek(1).is_ascii_alphanumeric() {
            self.pos += 1;
            return Ok(Tok::Imag);
        }
        if self.peek(0).is_ascii_alphabetic() || self.peek(0) == b'_' {
            return Err(self.err(start, "invalid character in number literal"));
        }
        Ok(if is_float { Tok::Float } else { Tok::Int })
    }

    fn string(&mut self, quote: u8) -> PResult<()> {
        let start = self.pos;
        self.pos += 1;
        loop {
            let c = self.peek(0);
            if self.pos >= self.src.len() || (quote == b'"' && c == b'\n') {
                return Err(self.err(start, "string literal not terminated"));
            }
            self.pos += 1;
            if c == b'\\' && quote == b'"' {
                self.pos += 1;
            } else if c == quote {
                return Ok(());
            }
        }
    }

    fn operator(&mut self) -> PResult<Tok> {
        let start = self.pos;
        let s = &self.src[self.pos..];
        // Longest match first.
        const OPS: &[(&str, Tok)] = &[
            ("%%=", Tok::ModModEq),
            ("&~=", Tok::AndNotEq),
            ("<<=", Tok::ShlEq),
            (">>=", Tok::ShrEq),
            ("&&=", Tok::CmpAndEq),
            ("||=", Tok::CmpOrEq),
            ("---", Tok::Uninit),
            ("..=", Tok::RangeFull),
            ("..<", Tok::RangeHalf),
            ("%%", Tok::ModMod),
            ("&~", Tok::AndNot),
            ("<<", Tok::Shl),
            (">>", Tok::Shr),
            ("&&", Tok::CmpAnd),
            ("||", Tok::CmpOr),
            ("+=", Tok::AddEq),
            ("-=", Tok::SubEq),
            ("*=", Tok::MulEq),
            ("/=", Tok::QuoEq),
            ("%=", Tok::ModEq),
            ("&=", Tok::AndEq),
            ("|=", Tok::OrEq),
            ("~=", Tok::XorEq),
            ("->", Tok::ArrowRight),
            ("++", Tok::Increment),
            ("--", Tok::Decrement),
            ("==", Tok::CmpEq),
            ("!=", Tok::NotEq),
            ("<=", Tok::LtEq),
            (">=", Tok::GtEq),
            ("..", Tok::Ellipsis),
            ("=", Tok::Eq),
            ("!", Tok::Not),
            ("#", Tok::Hash),
            ("@", Tok::At),
            ("$", Tok::Dollar),
            ("?", Tok::Question),
            ("^", Tok::Caret),
            ("+", Tok::Add),
            ("-", Tok::Sub),
            ("*", Tok::Mul),
            ("/", Tok::Quo),
            ("%", Tok::Mod),
            ("&", Tok::And),
            ("|", Tok::Or),
            ("~", Tok::Xor),
            ("<", Tok::Lt),
            (">", Tok::Gt),
            ("(", Tok::OpenParen),
            (")", Tok::CloseParen),
            ("[", Tok::OpenBracket),
            ("]", Tok::CloseBracket),
            ("{", Tok::OpenBrace),
            ("}", Tok::CloseBrace),
            (":", Tok::Colon),
            (";", Tok::Semicolon),
            (".", Tok::Period),
            (",", Tok::Comma),
            ("\\", Tok::Backslash),
        ];
        for (text, tok) in OPS {
            if s.starts_with(text.as_bytes()) {
                self.pos += text.len();
                return Ok(*tok);
            }
        }
        Err(self.err(start, format!("unexpected character {:?}", self.src[start] as char)))
    }
}

/// Decode the escape sequences of a string literal's source text (including quotes).
pub fn decode_string(text: &str) -> Result<Vec<u8>, String> {
    let b = text.as_bytes();
    if b.first() == Some(&b'`') {
        return Ok(b[1..b.len() - 1].to_vec());
    }
    let inner = &text[1..text.len() - 1];
    let mut out = Vec::with_capacity(inner.len());
    let mut chars = inner.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        let (_, e) = chars.next().ok_or("invalid escape")?;
        let mut hex = |n: usize| -> Result<u32, String> {
            let mut v = 0u32;
            for _ in 0..n {
                let (_, h) = chars.next().ok_or("invalid escape")?;
                v = v * 16 + h.to_digit(16).ok_or("invalid hex escape")?;
            }
            Ok(v)
        };
        match e {
            'a' => out.push(7),
            'b' => out.push(8),
            'e' => out.push(0x1b),
            'f' => out.push(12),
            'n' => out.push(b'\n'),
            'r' => out.push(b'\r'),
            't' => out.push(b'\t'),
            'v' => out.push(11),
            '\\' => out.push(b'\\'),
            '\'' => out.push(b'\''),
            '"' => out.push(b'"'),
            'x' => out.push(hex(2)? as u8),
            'u' | 'U' => {
                let cp = hex(if e == 'u' { 4 } else { 8 })?;
                let ch = char::from_u32(cp).ok_or("invalid unicode escape")?;
                let mut buf = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            }
            '0'..='7' => {
                let mut v = e.to_digit(8).unwrap();
                for _ in 0..2 {
                    let (_, d) = chars.next().ok_or("invalid octal escape")?;
                    v = v * 8 + d.to_digit(8).ok_or("invalid octal escape")?;
                }
                if v > 255 {
                    return Err("octal escape out of range".into());
                }
                out.push(v as u8);
            }
            _ => return Err(format!("unknown escape sequence '\\{e}'")),
        }
    }
    Ok(out)
}

/// Code point of a rune literal's source text (including quotes).
pub fn decode_rune(text: &str) -> Result<u32, String> {
    let as_str = format!("\"{}\"", &text[1..text.len() - 1]);
    let bytes = decode_string(&as_str)?;
    let s = std::str::from_utf8(&bytes).map_err(|_| "invalid rune literal".to_string())?;
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Ok(c as u32),
        // Byte escapes such as '\xff' are not valid UTF-8 on their own.
        _ if bytes.len() == 1 => Ok(bytes[0] as u32),
        _ => Err("rune literal must contain exactly one character".into()),
    }
}

/// Parse an integer literal (any base, `_` separators), arbitrary precision.
pub fn parse_int(text: &str) -> Result<crate::bignum::BigInt, String> {
    let clean: String = text.chars().filter(|&c| c != '_').collect();
    let (digits, radix) = match clean.get(..2) {
        Some("0x") => (&clean[2..], 16),
        Some("0b") => (&clean[2..], 2),
        Some("0o") => (&clean[2..], 8),
        Some("0d") => (&clean[2..], 10),
        Some("0z") => (&clean[2..], 12),
        _ => (&clean[..], 10),
    };
    if digits.is_empty() {
        return Err("invalid integer literal".into());
    }
    crate::bignum::BigInt::parse_radix(digits, radix).ok_or_else(|| "invalid integer literal".to_string())
}

pub fn parse_float(text: &str) -> Result<f64, String> {
    let clean: String = text.chars().filter(|&c| c != '_').collect();
    clean.parse::<f64>().map_err(|_| "invalid float literal".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(s: &str) -> Vec<Tok> {
        tokenize(s).unwrap().into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn semicolon_insertion() {
        assert_eq!(kinds("x := 1\ny"), vec![Tok::Ident, Tok::Colon, Tok::Eq, Tok::Int, Tok::Semicolon, Tok::Ident, Tok::Semicolon, Tok::Eof]);
        assert_eq!(kinds("a +\nb"), vec![Tok::Ident, Tok::Add, Tok::Ident, Tok::Semicolon, Tok::Eof]);
    }

    #[test]
    fn ranges_are_not_floats() {
        assert_eq!(kinds("0..<10"), vec![Tok::Int, Tok::RangeHalf, Tok::Int, Tok::Semicolon, Tok::Eof]);
        assert_eq!(kinds("1.5"), vec![Tok::Float, Tok::Semicolon, Tok::Eof]);
    }

    #[test]
    fn literals() {
        assert_eq!(parse_int("0xff_ff").unwrap().to_i128(), Some(0xffff));
        assert_eq!(parse_int("0b101").unwrap().to_i128(), Some(5));
        let big = parse_int("0x1_0000_0000_0000_0000_0000_0000_0000_0000").unwrap();
        assert_eq!(big, crate::bignum::BigInt::from_u128(1).shl(128));
        assert_eq!(parse_int("340282366920938463463374607431768211456").unwrap(), big);
        assert_eq!(decode_string(r#""a\n\x41é""#).unwrap(), "a\nAé".as_bytes());
        assert_eq!(decode_rune(r"'\n'").unwrap(), 10);
        assert_eq!(decode_rune("'é'").unwrap(), 0xe9);
    }
}
