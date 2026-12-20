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

/// Keyword lookup, dispatched on the first byte (M3A: a single `match` over all keyword
/// strings compared most identifiers against every keyword).
fn keyword(b: &[u8]) -> Option<Tok> {
    if b.len() < 2 || b.len() > 11 {
        return None;
    }
    let k = match b[0] {
        b'a' => match b {
            b"auto_cast" => Tok::AutoCast,
            _ => return None,
        },
        b'b' => match b {
            b"break" => Tok::Break,
            b"bit_set" => Tok::BitSet,
            b"bit_field" => Tok::BitField,
            _ => return None,
        },
        b'c' => match b {
            b"case" => Tok::Case,
            b"cast" => Tok::Cast,
            b"continue" => Tok::Continue,
            b"context" => Tok::Context,
            _ => return None,
        },
        b'd' => match b {
            b"do" => Tok::Do,
            b"defer" => Tok::Defer,
            b"distinct" => Tok::Distinct,
            b"dynamic" => Tok::Dynamic,
            _ => return None,
        },
        b'e' => match b {
            b"else" => Tok::Else,
            b"enum" => Tok::Enum,
            _ => return None,
        },
        b'f' => match b {
            b"for" => Tok::For,
            b"foreign" => Tok::Foreign,
            b"fallthrough" => Tok::Fallthrough,
            _ => return None,
        },
        b'i' => match b {
            b"if" => Tok::If,
            b"in" => Tok::In,
            b"import" => Tok::Import,
            _ => return None,
        },
        b'm' => match b {
            b"map" => Tok::Map,
            b"matrix" => Tok::Matrix,
            _ => return None,
        },
        b'n' => match b {
            b"not_in" => Tok::NotIn,
            _ => return None,
        },
        b'o' => match b {
            b"or_else" => Tok::OrElse,
            b"or_return" => Tok::OrReturn,
            b"or_break" => Tok::OrBreak,
            b"or_continue" => Tok::OrContinue,
            _ => return None,
        },
        b'p' => match b {
            b"proc" => Tok::Proc,
            b"package" => Tok::Package,
            _ => return None,
        },
        b'r' => match b {
            b"return" => Tok::Return,
            _ => return None,
        },
        b's' => match b {
            b"switch" => Tok::Switch,
            b"struct" => Tok::Struct,
            _ => return None,
        },
        b't' => match b {
            b"transmute" => Tok::Transmute,
            b"typeid" => Tok::Typeid,
            _ => return None,
        },
        b'u' => match b {
            b"union" => Tok::Union,
            b"using" => Tok::Using,
            _ => return None,
        },
        b'w' => match b {
            b"when" => Tok::When,
            b"where" => Tok::Where,
            _ => return None,
        },
        _ => return None,
    };
    Some(k)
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

/// Bytes that continue an identifier: ASCII letters, digits, `_`, and every byte of a
/// multi-byte UTF-8 sequence (M6.5: a table lookup per byte instead of three tests).
static IDENT_CONT: [bool; 256] = {
    let mut t = [false; 256];
    let mut i = 0;
    while i < 256 {
        let c = i as u8;
        t[i] = c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
        i += 1;
    }
    t
};

/// Length of the run of bytes at the start of `s` that satisfy `f`.
#[inline]
fn run_len(s: &[u8], f: impl Fn(u8) -> bool) -> usize {
    s.iter().position(|&c| !f(c)).unwrap_or(s.len())
}

pub struct Lexer<'s> {
    src: &'s [u8],
    pos: usize,
    insert_semi: bool,
}

pub fn tokenize(src: &str) -> PResult<Vec<Token>> {
    // A UTF-8 byte order mark at the start of the file is ignored (upstream `init_tokenizer`).
    let pos = if src.starts_with('\u{feff}') { 3 } else { 0 };
    let mut lx = Lexer { src: src.as_bytes(), pos, insert_semi: false };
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
                b' ' | b'\t' | b'\r' => self.pos += 1 + run_len(&self.src[self.pos + 1..], |d| matches!(d, b' ' | b'\t' | b'\r')),
                b'\n' => {
                    if self.insert_semi {
                        let at = self.pos;
                        self.pos += 1;
                        return Ok(self.newline_semi(at));
                    }
                    self.pos += 1;
                }
                // Upstream `tokenizer_get_token`: `\` continues the line (no ';' is inserted
                // for the newline that must follow it).
                b'\\' => {
                    let at = self.pos;
                    let mut i = self.pos + 1;
                    while matches!(self.src.get(i), Some(b' ' | b'\t' | b'\r')) {
                        i += 1;
                    }
                    let comment = self.src.get(i) == Some(&b'/') && self.src.get(i + 1) == Some(&b'/');
                    if !(comment || matches!(self.src.get(i), Some(b'\n') | None)) {
                        return Err(self.err(at, "Expected a newline after \\"));
                    }
                    self.insert_semi = false;
                    self.pos = i;
                }
                b'/' if self.peek(1) == b'/' => self.pos += run_len(&self.src[self.pos..], |d| d != b'\n'),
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
        let kind = if IDENT_CONT[c as usize] && !c.is_ascii_digit() {
            self.pos += 1 + run_len(&self.src[self.pos + 1..], |d| IDENT_CONT[d as usize]);
            // The source is valid UTF-8 and an identifier ends at an ASCII byte, so it needs
            // no validation (M5.5: `from_utf8` was 3% of loading `core:fmt`).
            keyword(&self.src[start..self.pos]).unwrap_or(Tok::Ident)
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
        let mut is_float = false;
        if self.peek(0) == b'0' && matches!(self.peek(1), b'x' | b'b' | b'o' | b'd' | b'z' | b'h') {
            let base = self.peek(1);
            self.pos += 2;
            // Only the base's digits (upstream `scan_mantissa(t, base)`): what follows starts
            // the next token, so `0x1p4` is `0x1` then `p4` (M5.5).
            let radix = match base {
                b'b' => 2,
                b'o' => 8,
                b'd' => 10,
                b'z' => 12,
                _ => 16,
            };
            while (self.peek(0) as char).is_digit(radix) || self.peek(0) == b'_' {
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
        // A letter after the digits starts the next token, as upstream (`123abc` is `123`
        // then `abc`, which the parser rejects).
        Ok(if is_float { Tok::Float } else { Tok::Int })
    }

    fn string(&mut self, quote: u8) -> PResult<()> {
        let start = self.pos;
        self.pos += 1;
        // A triple-quoted literal (`"""..."""`, raw ```` ```...``` ````; upstream
        // tokenizer, M5.5: `core:rexcode/isa/riscv/tablegen`): it may span lines and ends at
        // the next three quotes (an escaped quote does not end the `"""` form).
        if self.peek(0) == quote && self.peek(1) == quote {
            self.pos += 2;
            loop {
                if self.pos >= self.src.len() {
                    return Err(self.err(start, "Triple-quote multi-line string literal not terminated"));
                }
                let c = self.peek(0);
                self.pos += 1;
                if c == quote && self.peek(0) == quote && self.peek(1) == quote {
                    self.pos += 2;
                    return Ok(());
                }
                if c == b'\\' && quote == b'"' {
                    self.pos += 1;
                }
            }
        }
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

    /// Longest-match operator scan, dispatched on the first byte (M3A: replaces a linear
    /// scan of the operator table, which `tests::operator_table_oracle` keeps as the oracle).
    fn operator(&mut self) -> PResult<Tok> {
        let start = self.pos;
        let (b1, b2) = (self.peek(1), self.peek(2));
        let (tok, len) = match self.src[start] {
            b'%' => match (b1, b2) {
                (b'%', b'=') => (Tok::ModModEq, 3),
                (b'%', _) => (Tok::ModMod, 2),
                (b'=', _) => (Tok::ModEq, 2),
                _ => (Tok::Mod, 1),
            },
            b'&' => match (b1, b2) {
                (b'~', b'=') => (Tok::AndNotEq, 3),
                (b'&', b'=') => (Tok::CmpAndEq, 3),
                (b'~', _) => (Tok::AndNot, 2),
                (b'&', _) => (Tok::CmpAnd, 2),
                (b'=', _) => (Tok::AndEq, 2),
                _ => (Tok::And, 1),
            },
            b'<' => match (b1, b2) {
                (b'<', b'=') => (Tok::ShlEq, 3),
                (b'<', _) => (Tok::Shl, 2),
                (b'=', _) => (Tok::LtEq, 2),
                _ => (Tok::Lt, 1),
            },
            b'>' => match (b1, b2) {
                (b'>', b'=') => (Tok::ShrEq, 3),
                (b'>', _) => (Tok::Shr, 2),
                (b'=', _) => (Tok::GtEq, 2),
                _ => (Tok::Gt, 1),
            },
            b'|' => match (b1, b2) {
                (b'|', b'=') => (Tok::CmpOrEq, 3),
                (b'|', _) => (Tok::CmpOr, 2),
                (b'=', _) => (Tok::OrEq, 2),
                _ => (Tok::Or, 1),
            },
            b'-' => match (b1, b2) {
                (b'-', b'-') => (Tok::Uninit, 3),
                (b'=', _) => (Tok::SubEq, 2),
                (b'>', _) => (Tok::ArrowRight, 2),
                (b'-', _) => (Tok::Decrement, 2),
                _ => (Tok::Sub, 1),
            },
            b'.' => match (b1, b2) {
                (b'.', b'=') => (Tok::RangeFull, 3),
                (b'.', b'<') => (Tok::RangeHalf, 3),
                (b'.', _) => (Tok::Ellipsis, 2),
                _ => (Tok::Period, 1),
            },
            b'+' => match b1 {
                b'=' => (Tok::AddEq, 2),
                b'+' => (Tok::Increment, 2),
                _ => (Tok::Add, 1),
            },
            b'*' => {
                if b1 == b'=' {
                    (Tok::MulEq, 2)
                } else {
                    (Tok::Mul, 1)
                }
            }
            b'/' => {
                if b1 == b'=' {
                    (Tok::QuoEq, 2)
                } else {
                    (Tok::Quo, 1)
                }
            }
            b'~' => {
                if b1 == b'=' {
                    (Tok::XorEq, 2)
                } else {
                    (Tok::Xor, 1)
                }
            }
            b'=' => {
                if b1 == b'=' {
                    (Tok::CmpEq, 2)
                } else {
                    (Tok::Eq, 1)
                }
            }
            b'!' => {
                if b1 == b'=' {
                    (Tok::NotEq, 2)
                } else {
                    (Tok::Not, 1)
                }
            }
            b'#' => (Tok::Hash, 1),
            b'@' => (Tok::At, 1),
            b'$' => (Tok::Dollar, 1),
            b'?' => (Tok::Question, 1),
            b'^' => (Tok::Caret, 1),
            b'(' => (Tok::OpenParen, 1),
            b')' => (Tok::CloseParen, 1),
            b'[' => (Tok::OpenBracket, 1),
            b']' => (Tok::CloseBracket, 1),
            b'{' => (Tok::OpenBrace, 1),
            b'}' => (Tok::CloseBrace, 1),
            b':' => (Tok::Colon, 1),
            b';' => (Tok::Semicolon, 1),
            b',' => (Tok::Comma, 1),
            b'\\' => (Tok::Backslash, 1),
            _ => return Err(self.err(start, format!("unexpected character {:?}", self.src[start] as char))),
        };
        self.pos += len;
        Ok(tok)
    }
}

/// Decode the escape sequences of a string literal's source text (including quotes).
pub fn decode_string(text: &str) -> Result<Vec<u8>, String> {
    decode_string_at(text).map_err(|(m, _)| m)
}

/// A string literal's value, or the error and its byte offset in the literal (upstream
/// `exact_value_from_token`).
pub fn decode_string_at(text: &str) -> Result<Vec<u8>, (String, usize)> {
    let b = text.as_bytes();
    if b.len() >= 6 && (b.starts_with(b"\"\"\"") || b.starts_with(b"```")) {
        return decode_triple(text);
    }
    if b.first() == Some(&b'`') {
        // Carriage returns are removed from a raw string's value, so a file with CRLF line
        // ends gives the same strings (M5.5 final audit: they were kept; upstream
        // `unquote_string` with `has_carriage_return`, `strip_carriage_return`).
        return Ok(b[1..b.len() - 1].iter().copied().filter(|&c| c != b'\r').collect());
    }
    unescape(&text[1..text.len() - 1]).map_err(|m| (m, 0))
}

/// Upstream `unquote_string_triple` (M5.5): a single-line body is taken as is (escapes
/// decoded in the `"""` form); a multi-line body must start after the opening line and end
/// on a line of its own, whose leading whitespace is removed from every non-blank line
/// (blank lines become empty); line ends are normalised to `\n` and the last one is dropped.
fn decode_triple(text: &str) -> Result<Vec<u8>, (String, usize)> {
    let b = text.as_bytes();
    let raw = b[0] == b'`';
    let body = &b[3..b.len() - 3];
    let strip_cr = |x: &[u8]| -> Vec<u8> { x.iter().copied().filter(|&c| c != b'\r').collect() };
    let escapes = |x: Vec<u8>| -> Result<Vec<u8>, (String, usize)> {
        if raw {
            return Ok(x);
        }
        let s = String::from_utf8(x).map_err(|_| ("Invalid escape sequence in string literal".to_string(), 0))?;
        unescape(&s).map_err(|_| ("Invalid escape sequence in string literal".to_string(), 0))
    };
    let Some(first_nl) = body.iter().position(|&c| c == b'\n') else {
        return escapes(strip_cr(body));
    };
    if let Some(i) = body[..first_nl].iter().position(|&c| !matches!(c, b' ' | b'\t' | b'\r')) {
        return Err(("A multi-line string literal must begin on the line after the opening delimiter".into(), 3 + i));
    }
    let last_nl = body.iter().rposition(|&c| c == b'\n').expect("a newline");
    let indent = &body[last_nl + 1..];
    if let Some(i) = indent.iter().position(|&c| !matches!(c, b' ' | b'\t')) {
        return Err(("The closing delimiter of a multi-line string literal must be on its own line".into(), 3 + last_nl + 1 + i));
    }
    let content: &[u8] = if last_nl > first_nl { &body[first_nl + 1..last_nl] } else { &[] };
    let base = 3 + first_nl + 1;
    let mut out = Vec::with_capacity(content.len());
    let mut li = 0;
    loop {
        let le = content[li..].iter().position(|&c| c == b'\n').map_or(content.len(), |k| li + k);
        let mut line = &content[li..le];
        if line.last() == Some(&b'\r') {
            line = &line[..line.len() - 1];
        }
        if !line.iter().all(|&c| matches!(c, b' ' | b'\t')) {
            let ws = line.iter().take_while(|&&c| matches!(c, b' ' | b'\t')).count();
            for (k, &ic) in indent.iter().enumerate() {
                if line.get(k) != Some(&ic) {
                    let msg = if matches!(line.get(k), Some(b' ' | b'\t')) {
                        "The indentation of this line does not match the closing delimiter of the multi-line string literal"
                    } else {
                        "This line is indented less than the closing delimiter of the multi-line string literal"
                    };
                    return Err((msg.into(), base + li + ws));
                }
            }
            out.extend_from_slice(&line[indent.len()..]);
        }
        if le >= content.len() {
            break;
        }
        out.push(b'\n');
        li = le + 1;
    }
    escapes(out)
}

/// The text between a `"` string's quotes with its escapes decoded.
fn unescape(inner: &str) -> Result<Vec<u8>, String> {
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
                // Above U+10FFFF is invalid (upstream `unquote_char`); a surrogate code point
                // is accepted and encoded as U+FFFD, as upstream's `gb_utf8_encode_rune`
                // (M7, R-78: `'\uD800'` was rejected).
                if cp > 0x10_FFFF {
                    return Err("invalid unicode escape".into());
                }
                let ch = char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER);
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
    // Byte escapes such as '\xff' or '\377' are not valid UTF-8 on their own (M5 fix:
    // this was tested after the UTF-8 decoding, which rejected them).
    if bytes.len() == 1 {
        return Ok(bytes[0] as u32);
    }
    let s = std::str::from_utf8(&bytes).map_err(|_| "invalid rune literal".to_string())?;
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Ok(c as u32),
        _ => Err("rune literal must contain exactly one character".into()),
    }
}

/// Parse an integer literal (any base, `_` separators), arbitrary precision.
pub fn parse_int(text: &str) -> Result<crate::bignum::BigInt, String> {
    // Fast path (M3A): a plain decimal literal that fits in u64 needs no temporary
    // strings or bignum arithmetic. Same value as the general path (`tests::int_fast_path`).
    let b = text.as_bytes();
    if !b.is_empty() && b.len() <= 19 && b.iter().all(u8::is_ascii_digit) && !(b.len() >= 2 && b[0] == b'0' && b[1].is_ascii_alphabetic()) {
        let v = b.iter().fold(0u64, |v, &c| v * 10 + (c - b'0') as u64);
        return Ok(crate::bignum::BigInt::from_u128(v as u128));
    }
    parse_int_general(text)
}

fn parse_int_general(text: &str) -> Result<crate::bignum::BigInt, String> {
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

    /// The pre-M3A operator table (longest match first), kept as the oracle.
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

    /// The pre-M3A keyword list, kept as the oracle for `keyword`.
    const KEYWORDS: &[(&str, Tok)] = &[
        ("package", Tok::Package),
        ("import", Tok::Import),
        ("foreign", Tok::Foreign),
        ("proc", Tok::Proc),
        ("return", Tok::Return),
        ("if", Tok::If),
        ("else", Tok::Else),
        ("for", Tok::For),
        ("in", Tok::In),
        ("not_in", Tok::NotIn),
        ("switch", Tok::Switch),
        ("case", Tok::Case),
        ("fallthrough", Tok::Fallthrough),
        ("break", Tok::Break),
        ("continue", Tok::Continue),
        ("defer", Tok::Defer),
        ("when", Tok::When),
        ("struct", Tok::Struct),
        ("enum", Tok::Enum),
        ("union", Tok::Union),
        ("map", Tok::Map),
        ("bit_set", Tok::BitSet),
        ("bit_field", Tok::BitField),
        ("distinct", Tok::Distinct),
        ("using", Tok::Using),
        ("context", Tok::Context),
        ("cast", Tok::Cast),
        ("transmute", Tok::Transmute),
        ("auto_cast", Tok::AutoCast),
        ("or_else", Tok::OrElse),
        ("or_return", Tok::OrReturn),
        ("or_break", Tok::OrBreak),
        ("or_continue", Tok::OrContinue),
        ("where", Tok::Where),
        ("dynamic", Tok::Dynamic),
        ("matrix", Tok::Matrix),
        ("typeid", Tok::Typeid),
        ("do", Tok::Do),
    ];

    #[test]
    fn keyword_oracle() {
        let oracle = |s: &str| KEYWORDS.iter().find(|(w, _)| *w == s).map(|(_, k)| *k);
        let mut probes: Vec<String> = vec!["".into(), "x".into(), "int".into(), "f32".into(), "Proc".into(), "IF".into(), "or".into(), "auto".into()];
        for (w, _) in KEYWORDS {
            // The keyword, every prefix and one-byte extensions on both sides.
            for n in 0..=w.len() {
                probes.push(w[..n].to_string());
            }
            for c in ["_", "a", "s", "0"] {
                probes.push(format!("{w}{c}"));
                probes.push(format!("{c}{w}"));
            }
        }
        for p in &probes {
            assert_eq!(keyword(p.as_bytes()), oracle(p), "{p:?}");
        }
    }

    #[test]
    fn operator_table_oracle() {
        // Every string of up to three bytes over the operator alphabet (plus a letter and
        // end of input): the dispatching scanner must pick the same token and length as
        // the table's longest match.
        let alphabet: Vec<u8> = b"%&<>|-.+*/~=!#@$?^()[]{}:;,\\x".to_vec();
        let mut inputs: Vec<Vec<u8>> = Vec::new();
        for &a in &alphabet {
            inputs.push(vec![a]);
            for &b in &alphabet {
                inputs.push(vec![a, b]);
                for &c in &alphabet {
                    inputs.push(vec![a, b, c]);
                }
            }
        }
        for s in inputs {
            if s[0] == b'x' {
                continue;
            }
            let want = OPS.iter().find(|(t, _)| s.starts_with(t.as_bytes())).map(|(t, k)| (*k, t.len()));
            let mut lx = Lexer { src: &s, pos: 0, insert_semi: false };
            let got = lx.operator().ok().map(|k| (k, lx.pos));
            assert_eq!(got, want, "{:?}", String::from_utf8_lossy(&s));
        }
    }

    #[test]
    fn int_fast_path() {
        let mut cases: Vec<String> =
            ["0", "7", "00", "007", "10", "999999999", "1000000000", "18446744073709551615", "9999999999999999999", "1234567890123456789"]
                .iter()
                .map(|s| s.to_string())
                .collect();
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..2000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let digits = (x % 19 + 1) as usize;
            cases.push((x % 10u64.pow(digits as u32 - 1).max(1) * if digits > 1 { 10 } else { 1 } + x % 10).to_string());
        }
        for c in &cases {
            assert_eq!(parse_int(c), parse_int_general(c), "{c}");
        }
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
