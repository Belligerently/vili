//! Recursive-descent parser for the M1 subset.
//!
//! Structure and operator precedence follow the official parser
//! (src/parser.cpp: `token_precedence`, `parse_binary_expr`,
//! `skip_possible_newline_for_literal`). Valid Odin syntax outside the subset is
//! recognised where practical and reported with `Category::Unsupported`, so it is
//! never silently accepted or reported as a plain syntax error.

use crate::ast::*;
use crate::lexer::{self, Tok, Token};
use crate::source::{Category, Diag, PResult, Span};

pub fn parse_file(src: &str) -> PResult<File> {
    parse_package(src, &[0])
}

/// Parse a package whose files are concatenated in `src`; `file_starts[i]` is the offset
/// where file `i` begins (each file starts with its own `package` clause).
pub fn parse_package(src: &str, file_starts: &[u32]) -> PResult<File> {
    let mut f = File::default();
    parse_into(&mut f, src, file_starts)?;
    Ok(f)
}

/// Parse one more package into the program arena `f` (M4). `src` is the whole program
/// text so far; the package's files are concatenated at its end, starting at the
/// offsets `file_starts` (spans stay offsets into the whole text). Returns the new
/// package's index in `f.packages`.
pub fn parse_into(f: &mut File, src: &str, file_starts: &[u32]) -> PResult<usize> {
    let base = file_starts[0];
    let shift = |mut d: Diag| {
        d.span.lo += base;
        d.span.hi += base;
        d
    };
    let mut toks = lexer::tokenize(&src[base as usize..]).map_err(shift)?;
    for t in &mut toks {
        t.span.lo += base;
        t.span.hi += base;
    }
    // Arena capacities from the token count (measured on the synthetic workloads: about
    // 0.45 expressions and 0.1 statements per token), so the arenas rarely reallocate.
    let n = toks.len();
    let mut f_owned = std::mem::take(f);
    f_owned.exprs.reserve(n / 2);
    f_owned.stmts.reserve(n / 8);
    f_owned.expr_lists.reserve(n / 16);
    let pkg = f_owned.packages.len();
    f_owned.packages.push(PackageDecl::default());
    let mut heights = vec![0; f_owned.exprs.len()];
    heights.reserve(n / 2);
    let mut p = Parser {
        src,
        toks,
        p: 0,
        level: 0,
        depth: 0,
        nest: 0,
        peak: 0,
        heights,
        f: f_owned,
        pkg_files: file_starts.to_vec(),
        pkg: pkg as u32,
        cur_file: 0,
        s_exprs: Vec::new(),
        extra_decls: Vec::new(),
        s_stmts: Vec::new(),
        s_names: Vec::new(),
        s_clauses: Vec::new(),
        s_items: Vec::new(),
        no_compound: None,
    };
    let r = p.file();
    *f = p.f;
    r.map(|()| pkg)
}

struct Parser<'s> {
    src: &'s str,
    toks: Vec<Token>,
    p: usize,
    /// The file being built (arenas, list buffers, interner).
    f: File,
    /// Start offsets of the files of the package being parsed.
    pkg_files: Vec<u32>,
    /// Index of that package in `f.packages`.
    pkg: u32,
    /// Index of the file being parsed in `f.file_starts`.
    cur_file: u32,
    /// Scratch stacks for lists under construction: a list's items are pushed above a mark
    /// and moved into the file's shared buffer when the list is complete (nested lists are
    /// completed first, so they never interleave).
    s_exprs: Vec<ExprId>,
    /// Declarations after the first of `a, b :: x, y` (see `multi_const`).
    extra_decls: Vec<Decl>,
    s_stmts: Vec<StmtId>,
    s_names: Vec<Name>,
    s_clauses: Vec<CaseClause>,
    s_items: Vec<CaseItem>,
    /// Parenthesis depth (upstream `expr_level`): inside `(...)` newlines are ignored.
    level: i32,
    /// Recursion depth of `stmt`/`unary`, bounded so hostile input cannot exhaust the stack.
    depth: u32,
    /// Upstream's syntax-tree depth (`nesting_depth`) and the deepest level reached by the
    /// expression being parsed (`nesting_peak`): code deeper than `NESTING_LIMIT` is a
    /// syntax error, as in the official compiler (M5.5 hardening).
    nest: i32,
    peak: i32,
    /// Height of every expression tree built so far, indexed by `ExprId`.
    heights: Vec<u32>,
    /// Inside an `if`/`for`/`switch` header (at this paren level) a `{` after an operand
    /// starts the body, not a compound literal (upstream `expr_level = -1`).
    no_compound: Option<i32>,
}

/// Limits that keep every recursive pass (parser, checker, lowering) within its stack.
/// Real programs are far below them; exceeding one is reported, never a crash.
/// Callers must run the frontend on a thread with a large stack (the driver and the fuzzer
/// use `crate::FRONTEND_STACK`): unoptimized builds need several KiB per nesting level.
pub const MAX_NESTING: u32 = 1000;
pub const MAX_EXPR_HEIGHT: u32 = 4000;
/// Upstream `PARSER_MAX_NESTING_DEPTH`.
pub const NESTING_LIMIT: i32 = 100;

fn token_desc(t: &Token, src: &str) -> String {
    match t.kind {
        Tok::Eof => "end of file".into(),
        Tok::Semicolon if t.newline => "newline".into(),
        _ => format!("'{}'", &src[t.span.lo as usize..t.span.hi as usize]),
    }
}

impl<'s> Parser<'s> {
    fn cur(&self) -> Token {
        self.toks[self.p]
    }
    fn kind(&self) -> Tok {
        self.toks[self.p].kind
    }
    fn peek(&self, n: usize) -> Token {
        self.toks[(self.p + n).min(self.toks.len() - 1)]
    }
    fn advance(&mut self) -> Token {
        let t = self.toks[self.p];
        if t.kind != Tok::Eof {
            self.p += 1;
        }
        self.skip_ignored_newlines();
        t
    }
    fn skip_ignored_newlines(&mut self) {
        while self.level > 0 && self.toks[self.p].kind == Tok::Semicolon && self.toks[self.p].newline {
            self.p += 1;
        }
    }
    fn enter_parens(&mut self) {
        self.level += 1;
        self.skip_ignored_newlines();
    }
    fn text(&self, t: Token) -> &'s str {
        &self.src[t.span.lo as usize..t.span.hi as usize]
    }
    fn prev_end(&self) -> u32 {
        if self.p == 0 { 0 } else { self.toks[self.p - 1].span.hi }
    }
    fn syntax<T>(&self, span: Span, msg: impl Into<String>) -> PResult<T> {
        Err(Diag::new(span, Category::Syntax, msg))
    }
    fn unsupported<T>(&self, span: Span, what: &str) -> PResult<T> {
        Err(Diag::new(span, Category::Unsupported, format!("{what} is not supported by Vili yet")))
    }
    fn expect(&mut self, k: Tok, what: &str) -> PResult<Token> {
        if self.kind() == k {
            Ok(self.advance())
        } else {
            let t = self.cur();
            self.syntax(t.span, format!("Expected {what}, got {}", token_desc(&t, self.src)))
        }
    }
    fn new_expr(&mut self, span: Span, kind: ExprKind) -> ExprId {
        let id = ExprId(self.f.exprs.len() as u32);
        let h = |e: ExprId| self.heights[e.index()];
        let child = match kind {
            ExprKind::Paren(x) | ExprKind::Unary { x, .. } => h(x),
            ExprKind::Cast { ty, x } => h(ty).max(h(x)),
            ExprKind::Binary { l, r, .. } => h(l).max(h(r)),
            ExprKind::Ternary { cond, then_, else_ } => h(cond).max(h(then_)).max(h(else_)),
            ExprKind::Call { callee, args } => self.f.list(args).iter().map(|&a| h(a)).max().unwrap_or(0).max(h(callee)),
            _ => 0,
        };
        self.heights.push(child + 1);
        self.f.exprs.push(Expr { id, span, kind });
        id
    }
    fn new_stmt(&mut self, span: Span, kind: StmtKind) -> StmtId {
        let id = StmtId(self.f.stmts.len() as u32);
        self.f.stmts.push(Stmt { id, span, kind });
        id
    }
    fn espan(&self, e: ExprId) -> Span {
        self.f.expr(e).span
    }
    fn sspan(&self, s: StmtId) -> Span {
        self.f.stmt(s).span
    }
    fn close_exprs(&mut self, mark: usize) -> ExprList {
        let l = self.f.push_list(self.s_exprs[mark..].iter().copied());
        self.s_exprs.truncate(mark);
        l
    }
    fn close_stmts(&mut self, mark: usize) -> StmtList {
        let l = self.f.push_list(self.s_stmts[mark..].iter().copied());
        self.s_stmts.truncate(mark);
        l
    }
    /// Upstream `parse_check_nesting`.
    fn nest_check(&self, depth: i32, at: Span) -> PResult<()> {
        if depth <= NESTING_LIMIT {
            return Ok(());
        }
        self.syntax(at, format!("Code nested too deeply: the limit is {NESTING_LIMIT} levels. Break it apart into smaller pieces"))
    }
    /// Upstream `parse_nesting_push` (`nest_pop` undoes it).
    fn nest_push(&mut self) -> PResult<()> {
        self.nest += 1;
        self.peak = self.peak.max(self.nest);
        self.nest_check(self.nest, self.cur().span)
    }
    fn nest_pop(&mut self) {
        self.nest -= 1;
    }
    fn too_deep<T>(&self, span: Span) -> PResult<T> {
        Err(Diag::new(
            span,
            Category::Unsupported,
            format!("nesting deeper than {MAX_NESTING} levels (or expressions taller than {MAX_EXPR_HEIGHT}) is not supported by Vili yet"),
        ))
    }
    fn ident(&mut self) -> PResult<Name> {
        let t = self.expect(Tok::Ident, "an identifier")?;
        let sym = self.f.names.intern(self.text(t));
        Ok(Name { sym, span: t.span })
    }

    /// Statement terminator: `;`, a newline, or (implicitly) a closing `}` / end of file.
    fn expect_semi(&mut self) -> PResult<()> {
        match self.kind() {
            Tok::Semicolon => {
                self.advance();
                Ok(())
            }
            Tok::CloseBrace | Tok::Eof => Ok(()),
            _ => {
                // Upstream reports this at the end of the previous token.
                let t = self.cur();
                let at = self.prev_end() as usize;
                self.syntax(Span::new(at, at + 1), format!("Expected ';', got {}", token_desc(&t, self.src)))
            }
        }
    }

    /// `skip_possible_newline_for_literal`: allow `{` or `else` on the very next line.
    fn skip_newline_for_literal(&mut self) {
        let t = self.cur();
        if t.kind == Tok::Semicolon && t.newline {
            let next = self.peek(1);
            // `where` too (upstream `skip_possible_newline_for_literal`; M5).
            if matches!(next.kind, Tok::OpenBrace | Tok::Else | Tok::Where) {
                let between = &self.src[t.span.hi as usize..next.span.lo as usize];
                if !between.contains('\n') {
                    self.advance();
                }
            }
        }
    }

    /// `#+name rest-of-line` tags before a file's package clause.
    fn file_tags(&mut self) -> PResult<Vec<FileTag>> {
        let mut tags = Vec::new();
        loop {
            while self.kind() == Tok::Semicolon {
                self.advance();
            }
            let t = self.cur();
            if !(t.kind == Tok::Hash && self.peek(1).kind == Tok::Add && self.peek(1).span.lo == t.span.hi) {
                return Ok(tags);
            }
            let start = t.span.lo as usize;
            let line_end = self.src[start..].find('\n').map_or(self.src.len(), |i| start + i);
            let mut text = &self.src[start + 2..line_end];
            if let Some(i) = text.find("//") {
                text = &text[..i];
            }
            let text = text.trim();
            let (name, value) = match text.find(|c: char| c.is_whitespace()) {
                Some(i) => (&text[..i], text[i..].trim()),
                None => (text, ""),
            };
            if name.is_empty() {
                return self.syntax(t.span, "Expected a file tag name after '#+'");
            }
            tags.push(FileTag { name: name.to_string(), value: value.to_string(), span: Span::new(start, line_end) });
            while self.kind() != Tok::Eof && (self.cur().span.lo as usize) < line_end {
                self.p += 1;
            }
        }
    }

    /// Begin source file `k` of the package: its tags and package clause.
    fn file_header(&mut self, k: usize) -> PResult<()> {
        self.cur_file = self.f.file_starts.len() as u32;
        self.f.file_starts.push(self.pkg_files[k]);
        self.f.file_pkg.push(self.pkg);
        self.f.packages[self.pkg as usize].files.push(self.cur_file);
        let tags = self.file_tags()?;
        self.f.file_tags.push(tags);
        self.expect(Tok::Package, "'package'")?;
        let name = self.ident()?;
        let pkg = self.pkg as usize;
        if k == 0 {
            self.f.packages[pkg].name = name;
            if pkg == 0 {
                self.f.package = name;
            }
        } else if self.f.name(&name) != self.f.name(&self.f.packages[pkg].name) {
            let (a, b) = (self.f.name(&name).to_string(), self.f.name(&self.f.packages[pkg].name).to_string());
            return self.syntax(name.span, format!("Different package name '{a}', expected '{b}'"));
        }
        self.expect_semi()
    }

    /// Add a declaration to the arena (its file is the one being parsed).
    fn push_decl(&mut self, d: Decl) -> u32 {
        self.f.decls.push(d);
        self.f.decl_file.push(self.cur_file);
        self.f.decls.len() as u32 - 1
    }

    fn file(&mut self) -> PResult<()> {
        self.file_header(0)?;
        let mut next_file = 1;
        loop {
            if next_file < self.pkg_files.len() && (self.kind() == Tok::Eof || self.cur().span.lo >= self.pkg_files[next_file]) {
                // The next file of the package: its own package clause.
                self.file_header(next_file)?;
                next_file += 1;
                continue;
            }
            match self.kind() {
                Tok::Eof => break,
                Tok::Semicolon => {
                    self.advance();
                }
                _ => {
                    let d = self.top_decl()?;
                    let di = self.push_decl(d);
                    self.f.top.push(di);
                    for d in std::mem::take(&mut self.extra_decls) {
                        let di = self.push_decl(d);
                        self.f.top.push(di);
                    }
                    self.expect_semi()?;
                }
            }
        }
        Ok(())
    }

    fn attributes(&mut self) -> PResult<Vec<Attribute>> {
        let mut attrs = Vec::new();
        while self.kind() == Tok::At {
            self.advance();
            if self.kind() == Tok::Ident {
                let name = self.ident()?;
                attrs.push(Attribute { name, value: None });
            } else {
                self.expect(Tok::OpenParen, "'(' after '@'")?;
                loop {
                    if self.kind() == Tok::CloseParen {
                        break;
                    }
                    let name = self.ident()?;
                    let value = if self.kind() == Tok::Eq {
                        self.advance();
                        Some(self.expr()?)
                    } else {
                        None
                    };
                    attrs.push(Attribute { name, value });
                    if self.kind() == Tok::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect(Tok::CloseParen, "')'")?;
            }
            while self.kind() == Tok::Semicolon && self.cur().newline {
                self.advance();
            }
        }
        Ok(attrs)
    }

    /// A file-scope declaration: a statement for the nesting limit (upstream `parse_stmt`).
    fn top_decl(&mut self) -> PResult<Decl> {
        self.nest_push()?;
        let r = self.top_decl_inner();
        self.nest_pop();
        r
    }

    fn top_decl_inner(&mut self) -> PResult<Decl> {
        let t = self.cur();
        match t.kind {
            Tok::At => {
                let attrs = self.attributes()?;
                let mut d = self.top_decl()?;
                match &mut d {
                    Decl::Proc { attrs: inner, .. }
                    | Decl::Const { attrs: inner, .. }
                    | Decl::Var { attrs: inner, .. }
                    | Decl::ForeignImport { attrs: inner, .. }
                    | Decl::ForeignBlock { attrs: inner, .. }
                    | Decl::Import { attrs: inner, .. } => {
                        let mut all = attrs;
                        all.append(inner);
                        *inner = all;
                    }
                    _ => return self.unsupported(t.span, "attributes on this kind of declaration"),
                }
                Ok(d)
            }
            Tok::Import => {
                self.advance();
                let name = if self.kind() == Tok::Ident { Some(self.ident()?) } else { None };
                let pt = self.expect(Tok::Str, "an import path string")?;
                let path = lexer::decode_string(self.text(pt)).map_err(|e| Diag::new(pt.span, Category::Syntax, e))?;
                Ok(Decl::Import { name, path: String::from_utf8_lossy(&path).into_owned(), path_span: pt.span, span: t.span.to(pt.span), attrs: Vec::new() })
            }
            Tok::When => self.when_decl(),
            Tok::Hash => {
                let e = self.expr()?;
                Ok(Decl::Directive(e))
            }
            Tok::Using => self.unsupported(t.span, "'using' declarations"),
            Tok::Foreign => self.foreign_decl(),
            Tok::Ident => {
                let mut names = vec![self.ident()?];
                while self.kind() == Tok::Comma {
                    self.advance();
                    names.push(self.ident()?);
                }
                let colon = self.expect(Tok::Colon, "':' in declaration")?;
                if self.kind() == Tok::Colon {
                    self.advance();
                    if names.len() != 1 {
                        return self.multi_const(names, None);
                    }
                    return self.const_value(names.pop().unwrap(), None);
                }
                let ty = if self.kind() == Tok::Eq { None } else { Some(self.type_expr()?) };
                match self.kind() {
                    Tok::Colon => {
                        self.advance();
                        if names.len() != 1 {
                            return self.multi_const(names, ty);
                        }
                        self.const_value(names.pop().unwrap(), ty)
                    }
                    Tok::Eq => {
                        self.advance();
                        let values = self.expr_list()?;
                        let names = self.f.push_list(names);
                        Ok(Decl::Var { names, ty, values, span: colon.span, attrs: Vec::new() })
                    }
                    _ => {
                        let names = self.f.push_list(names);
                        Ok(Decl::Var { names, ty, values: ExprList::EMPTY, span: colon.span, attrs: Vec::new() })
                    }
                }
            }
            _ => self.syntax(t.span, format!("Expected a declaration, got {}", token_desc(&t, self.src))),
        }
    }

    /// `foreign import name "path"`, `foreign import name { "a", "b" }`, or a foreign block
    /// `foreign [lib] { ... }` (at `foreign`).
    fn foreign_decl(&mut self) -> PResult<Decl> {
        let kw = self.expect(Tok::Foreign, "'foreign'")?;
        if self.kind() == Tok::Import {
            self.advance();
            let name = if self.kind() == Tok::Ident { Some(self.ident()?) } else { None };
            let mut paths = Vec::new();
            let mut exprs = Vec::new();
            if self.kind() == Tok::OpenBrace {
                self.advance();
                self.enter_parens();
                while self.kind() != Tok::CloseBrace && self.kind() != Tok::Eof {
                    // Upstream `parse_foreign_decl`: each entry is an expression, checked as a
                    // constant string (M5.5).
                    let e = self.expr()?;
                    let x = &self.f.exprs[e.0 as usize];
                    if let ExprKind::Str(l) = x.kind {
                        paths.push((String::from_utf8_lossy(self.f.lit(l)).into_owned(), x.span));
                    } else {
                        exprs.push(e);
                    }
                    if self.kind() == Tok::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.level -= 1;
                self.expect(Tok::CloseBrace, "'}'")?;
            } else {
                let pt = self.expect(Tok::Str, "a library path string")?;
                let path = lexer::decode_string(self.text(pt)).map_err(|e| Diag::new(pt.span, Category::Syntax, e))?;
                paths.push((String::from_utf8_lossy(&path).into_owned(), pt.span));
            }
            return Ok(Decl::ForeignImport { name, paths, exprs, attrs: Vec::new() });
        }
        let lib = if self.kind() == Tok::Ident { Some(self.ident()?) } else { None };
        let items = self.foreign_items()?;
        Ok(Decl::ForeignBlock { lib, items, attrs: Vec::new(), span: kw.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize)) })
    }

    /// `{ item; ... }` of a foreign block (at `{`, possibly after a newline).
    fn foreign_items(&mut self) -> PResult<Vec<ForeignItem>> {
        self.skip_newline_for_literal();
        self.expect(Tok::OpenBrace, "'{'")?;
        let mut items = Vec::new();
        loop {
            match self.kind() {
                Tok::CloseBrace => break,
                Tok::Semicolon => {
                    self.advance();
                }
                Tok::When => {
                    items.push(self.foreign_when()?);
                    self.expect_semi()?;
                }
                Tok::At | Tok::Ident => {
                    let attrs = self.attributes()?;
                    let name = self.ident()?;
                    self.expect(Tok::Colon, "':'")?;
                    if self.kind() != Tok::Colon {
                        let ty = self.type_expr()?;
                        items.push(ForeignItem::Var { name, attrs, ty });
                        self.expect_semi()?;
                        continue;
                    }
                    self.advance();
                    if self.kind() != Tok::Proc {
                        return self.unsupported(self.cur().span, "non-procedure foreign constant declarations");
                    }
                    let lit = self.proc_lit()?;
                    if lit.body.is_some() || lit.is_type {
                        return self.syntax(lit.span, "Procedures in a foreign block must use '---'");
                    }
                    items.push(ForeignItem::Proc { name, attrs, lit });
                    self.expect_semi()?;
                }
                _ => {
                    let t = self.cur();
                    return self.syntax(t.span, format!("Expected a foreign procedure declaration, got {}", token_desc(&t, self.src)));
                }
            }
        }
        self.advance();
        Ok(items)
    }

    fn foreign_when(&mut self) -> PResult<ForeignItem> {
        let kw = self.expect(Tok::When, "'when'")?;
        let cond = self.header(|p| p.expr())?;
        let then_ = self.foreign_items()?;
        if self.cur().kind == Tok::Semicolon && self.cur().newline && self.peek(1).kind == Tok::Else {
            self.skip_newline_for_literal();
        }
        let else_ = if self.kind() == Tok::Else {
            self.advance();
            if self.kind() == Tok::When { vec![self.foreign_when()?] } else { self.foreign_items()? }
        } else {
            Vec::new()
        };
        let span = kw.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
        Ok(ForeignItem::When { cond, then_, else_, span })
    }

    /// File-scope `when cond { decls } [else when ... | else { decls }]` (at `when`).
    fn when_decl(&mut self) -> PResult<Decl> {
        let kw = self.expect(Tok::When, "'when'")?;
        let cond = self.header(|p| p.expr())?;
        let then_ = self.decl_block()?;
        if self.cur().kind == Tok::Semicolon && self.cur().newline && self.peek(1).kind == Tok::Else {
            self.skip_newline_for_literal();
        }
        let else_ = if self.kind() == Tok::Else {
            self.advance();
            if self.kind() == Tok::When {
                self.nest_push()?;
                let d = self.when_decl();
                self.nest_pop();
                let d = d?;
                vec![self.push_decl(d)]
            } else {
                self.decl_block()?
            }
        } else {
            Vec::new()
        };
        let span = kw.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
        Ok(Decl::When { cond, then_, else_, span })
    }

    /// `{ decl; decl; ... }` (the body of a file-scope `when`): indices of its
    /// declarations, which are added to the arena.
    fn decl_block(&mut self) -> PResult<Vec<u32>> {
        self.skip_newline_for_literal();
        self.expect(Tok::OpenBrace, "'{'")?;
        let mut decls = Vec::new();
        let r = self.nest_push().and_then(|_| self.decl_block_items(&mut decls));
        self.nest_pop();
        r?;
        Ok(decls)
    }

    fn decl_block_items(&mut self, decls: &mut Vec<u32>) -> PResult<()> {
        loop {
            match self.kind() {
                Tok::CloseBrace => break,
                Tok::Eof => return self.syntax(self.cur().span, "Expected '}', got end of file"),
                Tok::Semicolon => {
                    self.advance();
                }
                _ => {
                    let d = self.top_decl()?;
                    decls.push(self.push_decl(d));
                    for d in std::mem::take(&mut self.extra_decls) {
                        decls.push(self.push_decl(d));
                    }
                    self.expect_semi()?;
                }
            }
        }
        self.advance();
        Ok(())
    }

    /// Is `#force_inline proc` / `#force_no_inline proc` next?
    fn inline_proc_ahead(&self) -> bool {
        self.kind() == Tok::Hash
            && self.peek(1).kind == Tok::Ident
            && matches!(self.text(self.peek(1)), "force_inline" | "force_no_inline")
            && self.peek(2).kind == Tok::Proc
    }

    /// `a, b :: x, y` (M5.5): one constant declaration per name. The first is returned; the
    /// others wait in `extra_decls` for the declaration list (upstream checks them as
    /// separate entities of one `ValueDecl`).
    fn multi_const(&mut self, names: Vec<Name>, ty: Option<ExprId>) -> PResult<Decl> {
        let mut values = vec![self.expr()?];
        while self.kind() == Tok::Comma {
            self.advance();
            values.push(self.expr()?);
        }
        if values.len() != names.len() {
            // Upstream `parse_value_decl`, at the first value.
            return self.syntax(self.espan(values[0]), format!("Expected {} expressions on the right hand side, got {}", names.len(), values.len()));
        }
        let mut decls: Vec<Decl> = names.into_iter().zip(values).map(|(name, value)| Decl::Const { name, ty, value, attrs: Vec::new() }).collect();
        let first = decls.remove(0);
        self.extra_decls.extend(decls);
        Ok(first)
    }

    fn const_value(&mut self, name: Name, ty: Option<ExprId>) -> PResult<Decl> {
        let is_proc = (self.kind() == Tok::Proc && self.peek(1).kind != Tok::OpenBrace) || self.inline_proc_ahead();
        if is_proc {
            let inline = if self.kind() == Tok::Hash {
                self.advance();
                let d = self.advance();
                Some(self.text(d) == "force_inline")
            } else {
                None
            };
            // Upstream parses the value as an expression: one unary level.
            self.nest_push()?;
            let lit = self.proc_lit();
            self.nest_pop();
            let mut lit = lit?;
            lit.inline = inline;
            if lit.is_type {
                let idx = self.f.procs.len() as u32;
                let span = lit.span;
                self.f.procs.push(lit);
                let value = self.new_expr(span, ExprKind::Proc(idx));
                return Ok(Decl::Const { name, ty, value, attrs: Vec::new() });
            }
            if let Some(t) = ty {
                return self.unsupported(self.espan(t), "typed procedure constants");
            }
            return Ok(Decl::Proc { name, attrs: Vec::new(), lit });
        }
        let value = self.expr()?;
        Ok(Decl::Const { name, ty, value, attrs: Vec::new() })
    }

    /// Parameter directives (`#no_alias`, `#any_int`, ...) before a parameter.
    fn param_directives(&mut self) -> PResult<u16> {
        let mut flags = 0;
        while self.kind() == Tok::Hash {
            let h = self.advance();
            let d = self.ident()?;
            flags |= match self.f.name(&d) {
                "c_vararg" => pflag::C_VARARG,
                "no_alias" => pflag::NO_ALIAS,
                "any_int" => pflag::ANY_INT,
                "const" => pflag::CONST,
                "by_ptr" => pflag::BY_PTR,
                "no_broadcast" => pflag::NO_BROADCAST,
                other => return self.unsupported(h.span.to(d.span), &format!("parameter directive #{other}")),
            };
        }
        Ok(flags)
    }

    /// Do `[$]name {, [$]name} :` (named parameters) start here?
    fn named_params_ahead(&self) -> bool {
        let mut i = 0;
        loop {
            // `#any_int a, #any_int b: T` (M5.5: `core:time`): directives before each name.
            while self.peek(i).kind == Tok::Hash && self.peek(i + 1).kind == Tok::Ident {
                i += 2;
            }
            if self.peek(i).kind == Tok::Dollar {
                i += 1;
            }
            if self.peek(i).kind != Tok::Ident {
                return false;
            }
            match self.peek(i + 1).kind {
                Tok::Colon => return true,
                Tok::Comma => i += 2,
                _ => return false,
            }
        }
    }

    /// A parameter list up to (not including) `close`.
    fn params(&mut self, close: Tok) -> PResult<Vec<Param>> {
        let mut params = Vec::new();
        while self.kind() != close {
            let mut flags = self.param_directives()?;
            if self.kind() == Tok::Using {
                self.advance();
                flags |= pflag::USING;
            }
            if self.named_params_ahead() {
                let mut group = Vec::new();
                loop {
                    if !group.is_empty() {
                        flags |= self.param_directives()?;
                    }
                    let poly = if self.kind() == Tok::Dollar {
                        self.advance();
                        true
                    } else {
                        false
                    };
                    group.push((self.ident()?, poly));
                    if self.kind() == Tok::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect(Tok::Colon, "':'")?;
                let (ty, default) = if self.kind() == Tok::Eq {
                    self.advance();
                    (None, Some(self.expr()?))
                } else {
                    if self.kind() == Tok::Ellipsis {
                        self.advance();
                        flags |= pflag::VARIADIC;
                    }
                    let ty = self.type_expr()?;
                    let default = if self.kind() == Tok::Eq {
                        self.advance();
                        Some(self.expr()?)
                    } else {
                        None
                    };
                    (Some(ty), default)
                };
                // Upstream reports it at the token after the default value.
                if default.is_some() && group.len() > 1 {
                    return self.syntax(self.cur().span, "Default parameters can only be applied to single values");
                }
                if flags & pflag::C_VARARG != 0 && flags & pflag::VARIADIC == 0 {
                    return self.syntax(group[0].0.span, "#c_vararg requires a variadic '..' parameter");
                }
                for (name, poly) in group {
                    let f = flags | if poly { pflag::POLY_CONST } else { 0 };
                    params.push(Param { name, ty, default, flags: f, c_vararg: f & pflag::C_VARARG != 0 });
                }
            } else {
                if self.kind() == Tok::Ellipsis {
                    self.advance();
                    flags |= pflag::VARIADIC;
                }
                let ty = self.type_expr()?;
                let span = self.espan(ty);
                let name = Name { sym: self.f.names.intern("_"), span };
                flags |= pflag::UNNAMED;
                params.push(Param { name, ty: Some(ty), default: None, flags, c_vararg: flags & pflag::C_VARARG != 0 });
            }
            if self.kind() == Tok::Comma {
                self.advance();
                while self.kind() == Tok::Semicolon && self.cur().newline {
                    self.advance();
                }
            } else {
                break;
            }
        }
        if let Some(i) = params.iter().position(|p| p.has(pflag::VARIADIC)) {
            // Parameters after the variadic one must have default values (`loc := #caller_location`).
            if i + 1 < params.len() && !params[i + 1..].iter().all(|q| (q.ty == params[i].ty && q.has(pflag::VARIADIC)) || q.default.is_some()) {
                return self.syntax(params[i + 1].name.span, "Variadic parameter must be the last parameter");
            }
        }
        Ok(params)
    }

    /// `proc ["cc"] (params) [-> results] [#tags] [where ...] [body | ---]` (at `proc`). A
    /// signature with neither a body nor `---` is a procedure type.
    fn proc_lit(&mut self) -> PResult<ProcLit> {
        self.proc_sig(true)
    }

    fn proc_sig(&mut self, allow_body: bool) -> PResult<ProcLit> {
        let start = self.expect(Tok::Proc, "'proc'")?.span;
        let cc = if self.kind() == Tok::Str {
            let t = self.advance();
            let s = lexer::decode_string(self.text(t)).map_err(|e| Diag::new(t.span, Category::Syntax, e))?;
            Some((String::from_utf8_lossy(&s).into_owned(), t.span))
        } else {
            None
        };
        self.expect(Tok::OpenParen, "'('")?;
        self.enter_parens();
        let params = self.params(Tok::CloseParen)?;
        self.level -= 1;
        self.expect(Tok::CloseParen, "')'")?;
        let mut results = Vec::new();
        let mut result_defaults = Vec::new();
        let mut diverging = false;
        if self.kind() == Tok::ArrowRight {
            self.advance();
            match self.kind() {
                Tok::Not => {
                    self.advance();
                    diverging = true;
                }
                Tok::OpenParen => {
                    self.advance();
                    self.enter_parens();
                    while self.kind() != Tok::CloseParen {
                        // `name: T`, `a, b: T` or a bare type.
                        if self.kind() == Tok::Ident && matches!(self.peek(1).kind, Tok::Colon | Tok::Comma) && self.named_results_ahead() {
                            let mut group = vec![self.ident()?];
                            while self.kind() == Tok::Comma {
                                self.advance();
                                group.push(self.ident()?);
                            }
                            self.expect(Tok::Colon, "':'")?;
                            let (ty, default) = if self.kind() == Tok::Eq {
                                // `name := value` (M5.5): the type is the value's; see
                                // `ProcLit::result_inferred`.
                                self.advance();
                                let d = self.expr()?;
                                (d, Some(d))
                            } else {
                                let ty = self.type_expr()?;
                                let d = if self.kind() == Tok::Eq {
                                    self.advance();
                                    Some(self.expr()?)
                                } else {
                                    None
                                };
                                (ty, d)
                            };
                            if default.is_some() && group.len() > 1 {
                                return self.syntax(self.cur().span, "Default parameters can only be applied to single values");
                            }
                            for n in group {
                                results.push((Some(n), ty));
                                result_defaults.push(default);
                            }
                        } else {
                            let ty = self.type_expr()?;
                            results.push((None, ty));
                            result_defaults.push(None);
                        }
                        if self.kind() == Tok::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.level -= 1;
                    self.expect(Tok::CloseParen, "')'")?;
                    if results.iter().any(|r| r.0.is_some()) && results.iter().any(|r| r.0.is_none()) {
                        return self.syntax(self.espan(results[0].1), "Mixture of named and unnamed results");
                    }
                }
                _ => {
                    results.push((None, self.type_expr()?));
                    result_defaults.push(None);
                }
            }
        }
        if self.kind() == Tok::Semicolon && self.cur().newline && self.peek(1).kind == Tok::Where {
            self.advance();
        }
        let mut tags = Vec::new();
        while self.kind() == Tok::Hash && self.peek(1).kind == Tok::Ident && !matches!(self.text(self.peek(1)), "force_inline" | "force_no_inline") {
            self.advance();
            tags.push(self.ident()?);
        }
        let mut where_clauses = Vec::new();
        if self.kind() == Tok::Where {
            self.advance();
            loop {
                where_clauses.push(self.header(|p| p.expr())?);
                if self.kind() == Tok::Comma {
                    self.advance();
                } else {
                    break;
                }
            }
            while self.kind() == Tok::Hash && self.peek(1).kind == Tok::Ident {
                self.advance();
                tags.push(self.ident()?);
            }
        }
        let mut lit = ProcLit {
            span: start.to(Span::new(self.prev_end() as usize, self.prev_end() as usize)),
            cc,
            params,
            results,
            result_defaults,
            diverging,
            body: None,
            is_type: true,
            inline: None,
            tags,
            where_clauses,
        };
        if !allow_body {
            return Ok(lit);
        }
        if self.kind() == Tok::Uninit {
            let t = self.advance();
            lit.span = start.to(t.span);
            lit.is_type = false;
            return Ok(lit);
        }
        self.skip_newline_for_literal();
        if self.kind() == Tok::OpenBrace {
            // Upstream `parse_body`: a procedure body starts at expression level 0, so its
            // newlines end statements even inside a call's parentheses.
            let (saved_level, saved_nc) = (self.level, self.no_compound.take());
            self.level = 0;
            let body = self.block();
            self.level = saved_level;
            self.no_compound = saved_nc;
            self.skip_ignored_newlines();
            let body = body?;
            lit.span = start.to(body.span);
            lit.body = Some(body);
            lit.is_type = false;
        }
        Ok(lit)
    }

    /// In a result list, does `a, b, c :` (names followed by a colon) start here?
    fn named_results_ahead(&self) -> bool {
        let mut i = 0;
        loop {
            if self.peek(i).kind != Tok::Ident {
                return false;
            }
            match self.peek(i + 1).kind {
                Tok::Colon => return true,
                Tok::Comma => i += 2,
                _ => return false,
            }
        }
    }

    /// Push a procedure literal/type and return its expression.
    fn proc_expr(&mut self, lit: ProcLit) -> ExprId {
        let idx = self.f.procs.len() as u32;
        let span = lit.span;
        self.f.procs.push(lit);
        self.new_expr(span, ExprKind::Proc(idx))
    }

    /// `(args)` after a callee (at `(`): positional, named (`name = x`) and spread (`..x`)
    /// arguments.
    fn call_args(&mut self, callee: ExprId) -> PResult<ExprId> {
        self.advance();
        self.enter_parens();
        let saved = self.no_compound.take();
        let mark = self.s_exprs.len();
        if let ExprKind::ArrowSel { x, .. } = self.f.expr(callee).kind {
            let span = self.espan(x);
            let a = self.new_expr(span, ExprKind::ArrowArg(x));
            self.s_exprs.push(a);
        }
        loop {
            if self.kind() == Tok::CloseParen {
                break;
            }
            let a = if self.kind() == Tok::Ellipsis {
                let t = self.advance();
                let x = self.expr()?;
                let span = t.span.to(self.espan(x));
                self.new_expr(span, ExprKind::Spread(x))
            } else {
                let a = self.expr()?;
                if self.kind() == Tok::Eq {
                    self.advance();
                    let v = self.expr()?;
                    let span = self.espan(a).to(self.espan(v));
                    self.new_expr(span, ExprKind::FieldValue { field: a, value: v })
                } else {
                    a
                }
            };
            self.s_exprs.push(a);
            if self.kind() == Tok::Comma {
                self.advance();
            } else {
                break;
            }
        }
        self.no_compound = saved;
        self.level -= 1;
        let close = self.expect(Tok::CloseParen, "')'")?;
        let args = self.close_exprs(mark);
        let span = self.espan(callee).to(close.span);
        Ok(self.new_expr(span, ExprKind::Call { callee, args }))
    }

    /// `#name ...` in type or operand position (at `#`).
    fn hash_operand(&mut self) -> PResult<ExprId> {
        let h = self.expect(Tok::Hash, "'#'")?;
        let name = self.ident()?;
        let span = h.span.to(name.span);
        match self.f.name(&name) {
            "type" => self.type_expr(),
            "simd" | "soa" | "sparse" | "row_major" | "column_major" => {
                let ty = self.type_expr()?;
                let span = span.to(self.espan(ty));
                Ok(self.new_expr(span, ExprKind::TypeDirective { name, arg: None, ty }))
            }
            "relative" => {
                self.expect(Tok::OpenParen, "'('")?;
                self.enter_parens();
                let arg = self.type_expr()?;
                self.level -= 1;
                self.expect(Tok::CloseParen, "')'")?;
                let ty = self.type_expr()?;
                let span = span.to(self.espan(ty));
                Ok(self.new_expr(span, ExprKind::TypeDirective { name, arg: Some(arg), ty }))
            }
            "must_tail" => {
                let x = self.unary()?;
                let span = span.to(self.espan(x));
                Ok(self.new_expr(span, ExprKind::MustTail(x)))
            }
            "force_inline" | "force_no_inline" => {
                let inline = self.f.name(&name) == "force_inline";
                if self.kind() == Tok::Proc {
                    let mut lit = self.proc_lit()?;
                    lit.inline = Some(inline);
                    return Ok(self.proc_expr(lit));
                }
                let x = self.unary()?;
                let span = span.to(self.espan(x));
                Ok(self.new_expr(span, ExprKind::InlineCall { inline, x }))
            }
            "bounds_check" | "no_bounds_check" => {
                // An expression is never one of the statements the directive applies to
                // (upstream `parse_check_directive_for_statement`, M6.5).
                let d = self.f.name(&name).to_string();
                self.expr()?;
                self.syntax(name.span, check_directive_msg(&d))
            }
            "partial" => {
                let x = self.unary()?;
                if matches!(self.f.exprs[x.index()].kind, ExprKind::Compound { .. }) {
                    self.f.partial_lits.insert(x);
                }
                Ok(x)
            }
            // See the statement form.
            "type_assert" | "no_type_assert" => self.unary(),
            _ => {
                let mut span = span;
                let args = if self.kind() == Tok::OpenParen {
                    self.advance();
                    self.enter_parens();
                    let mark = self.s_exprs.len();
                    while self.kind() != Tok::CloseParen {
                        let a = self.expr()?;
                        self.s_exprs.push(a);
                        if self.kind() == Tok::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.level -= 1;
                    let close = self.expect(Tok::CloseParen, "')'")?;
                    span = span.to(close.span);
                    self.close_exprs(mark)
                } else {
                    ExprList::EMPTY
                };
                Ok(self.new_expr(span, ExprKind::Directive { name, args }))
            }
        }
    }

    /// A type (upstream `parse_type`: one level deeper).
    fn type_expr(&mut self) -> PResult<ExprId> {
        self.nest_push()?;
        let outer = self.peak;
        self.peak = self.nest;
        let r = self.type_operand();
        self.peak = self.peak.max(outer);
        self.nest_pop();
        r
    }

    /// A type without the level `parse_type` adds (upstream `parse_operand` on a type).
    fn type_operand(&mut self) -> PResult<ExprId> {
        let t = self.cur();
        match t.kind {
            Tok::Ident => {
                self.advance();
                let sym = self.f.names.intern(self.text(t));
                let mut x = self.new_expr(t.span, ExprKind::Ident(sym));
                while self.kind() == Tok::Period && self.peek(1).kind == Tok::Ident {
                    self.advance();
                    let name = self.ident()?;
                    let span = self.espan(x).to(name.span);
                    x = self.new_expr(span, ExprKind::Selector { x, name });
                }
                if self.kind() == Tok::OpenParen {
                    x = self.call_args(x)?;
                }
                Ok(x)
            }
            Tok::OpenParen => {
                // Any expression inside parentheses (upstream: `distinct (A when C else B)`).
                self.advance();
                self.enter_parens();
                let inner = self.expr()?;
                self.level -= 1;
                self.expect(Tok::CloseParen, "')'")?;
                Ok(inner)
            }
            Tok::Caret => {
                self.advance();
                let elem = self.type_expr()?;
                let span = t.span.to(self.espan(elem));
                Ok(self.new_expr(span, ExprKind::PointerType(elem)))
            }
            Tok::OpenBracket => self.array_type(),
            Tok::Distinct => {
                self.advance();
                let base = self.type_expr()?;
                let span = t.span.to(self.espan(base));
                Ok(self.new_expr(span, ExprKind::DistinctType(base)))
            }
            Tok::Struct | Tok::Enum | Tok::Union | Tok::BitSet | Tok::BitField => self.type_lit(),
            Tok::Map => {
                self.advance();
                self.expect(Tok::OpenBracket, "'['")?;
                self.enter_parens();
                let key = self.type_expr()?;
                self.level -= 1;
                self.expect(Tok::CloseBracket, "']'")?;
                let value = self.type_expr()?;
                let span = t.span.to(self.espan(value));
                Ok(self.new_expr(span, ExprKind::MapType { key, value }))
            }
            Tok::Matrix => {
                self.advance();
                self.expect(Tok::OpenBracket, "'['")?;
                self.enter_parens();
                let rows = self.expr()?;
                self.expect(Tok::Comma, "','")?;
                let cols = self.expr()?;
                self.level -= 1;
                self.expect(Tok::CloseBracket, "']'")?;
                let elem = self.type_expr()?;
                let span = t.span.to(self.espan(elem));
                Ok(self.new_expr(span, ExprKind::MatrixType { rows, cols, elem }))
            }
            Tok::Proc => {
                let lit = self.proc_sig(false)?;
                Ok(self.proc_expr(lit))
            }
            Tok::Typeid => {
                self.advance();
                let spec = if self.kind() == Tok::Quo {
                    self.advance();
                    Some(self.type_expr()?)
                } else {
                    None
                };
                let span = t.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
                Ok(self.new_expr(span, ExprKind::TypeidType(spec)))
            }
            Tok::Dollar => {
                self.advance();
                let name = self.ident()?;
                let spec = if self.kind() == Tok::Quo {
                    self.advance();
                    Some(self.type_expr()?)
                } else {
                    None
                };
                let span = t.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
                Ok(self.new_expr(span, ExprKind::PolyType { name, spec }))
            }
            Tok::Hash => self.hash_operand(),
            _ => self.syntax(t.span, format!("Expected a type, got {}", token_desc(&t, self.src))),
        }
    }

    /// `[N]T`, `[?]T`, `[]T`, `[^]T` (at `[`).
    fn array_type(&mut self) -> PResult<ExprId> {
        let open = self.expect(Tok::OpenBracket, "'['")?;
        let kind = match self.kind() {
            Tok::CloseBracket => {
                self.advance();
                ExprKind::SliceType(self.type_expr()?)
            }
            Tok::Caret if self.peek(1).kind == Tok::CloseBracket => {
                self.advance();
                self.advance();
                ExprKind::MultiPointerType(self.type_expr()?)
            }
            Tok::Question if self.peek(1).kind == Tok::CloseBracket => {
                self.advance();
                self.advance();
                ExprKind::ArrayType { len: None, elem: self.type_expr()? }
            }
            Tok::Dynamic if self.peek(1).kind == Tok::CloseBracket => {
                self.advance();
                self.advance();
                ExprKind::DynArrayType(self.type_expr()?)
            }
            Tok::Dynamic if self.peek(1).kind == Tok::Semicolon && !self.peek(1).newline => {
                self.advance();
                self.advance();
                self.enter_parens();
                let cap = self.expr()?;
                self.level -= 1;
                self.expect(Tok::CloseBracket, "']'")?;
                let elem = self.type_expr()?;
                let span = open.span.to(self.espan(elem));
                return Ok(self.new_expr(span, ExprKind::FixedDynArrayType { cap, elem }));
            }
            _ => {
                self.enter_parens();
                let len = self.expr()?;
                self.level -= 1;
                self.expect(Tok::CloseBracket, "']'")?;
                ExprKind::ArrayType { len: Some(len), elem: self.type_expr()? }
            }
        };
        let elem = match kind {
            ExprKind::SliceType(e) | ExprKind::MultiPointerType(e) | ExprKind::DynArrayType(e) | ExprKind::ArrayType { elem: e, .. } => e,
            _ => unreachable!(),
        };
        let span = open.span.to(self.espan(elem));
        Ok(self.new_expr(span, kind))
    }

    /// `#name` or `#name(expr)` directives on record types.
    fn record_directives(&mut self) -> PResult<Vec<(Name, Option<ExprId>)>> {
        let mut out = Vec::new();
        while self.kind() == Tok::Hash {
            self.advance();
            let n = self.ident()?;
            let arg = if self.kind() == Tok::OpenParen {
                // Kept as a parenthesized expression, as upstream (diagnostics point at '(').
                let open = self.advance().span;
                self.enter_parens();
                let e = self.expr()?;
                self.level -= 1;
                let close = self.expect(Tok::CloseParen, "')'")?;
                Some(self.new_expr(open.to(close.span), ExprKind::Paren(e)))
            } else {
                None
            };
            out.push((n, arg));
        }
        Ok(out)
    }

    /// `($T: typeid, $N: int)` after `struct`/`union`.
    fn record_params(&mut self) -> PResult<Vec<Param>> {
        if self.kind() != Tok::OpenParen {
            return Ok(Vec::new());
        }
        self.advance();
        self.enter_parens();
        let params = self.params(Tok::CloseParen)?;
        self.level -= 1;
        self.expect(Tok::CloseParen, "')'")?;
        Ok(params)
    }

    fn where_clauses(&mut self) -> PResult<Vec<ExprId>> {
        let mut out = Vec::new();
        if self.kind() == Tok::Where {
            self.advance();
            loop {
                out.push(self.header(|p| p.expr())?);
                if self.kind() == Tok::Comma {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// An optional field tag string after a field's type.
    fn field_tag(&mut self) -> PResult<Option<LitId>> {
        if self.kind() != Tok::Str {
            return Ok(None);
        }
        let t = self.advance();
        let bytes = lexer::decode_string(self.text(t)).map_err(|e| Diag::new(t.span, Category::Syntax, e))?;
        Ok(Some(self.f.add_lit(&bytes)))
    }

    /// At a struct field: is it `a, b: T` (identifiers, then `:`)?
    fn named_fields_ahead(&self) -> bool {
        let mut k = 0;
        loop {
            if self.peek(k).kind != Tok::Ident {
                return false;
            }
            match self.peek(k + 1).kind {
                Tok::Colon => return true,
                Tok::Comma => k += 2,
                _ => return false,
            }
        }
    }

    fn type_lit(&mut self) -> PResult<ExprId> {
        let t = self.advance();
        let lit = match t.kind {
            Tok::Struct => {
                let params = self.record_params()?;
                let (mut packed, mut raw_union, mut align, mut directives) = (false, false, None, Vec::new());
                for (n, arg) in self.record_directives()? {
                    match (self.f.name(&n), arg) {
                        ("packed", None) => packed = true,
                        ("raw_union", None) => raw_union = true,
                        ("align", Some(a)) => align = Some(a),
                        _ => directives.push((n, arg)),
                    }
                }
                self.skip_newline_for_literal();
                let where_clauses = self.where_clauses()?;
                self.skip_newline_for_literal();
                self.expect(Tok::OpenBrace, "'{'")?;
                self.enter_parens();
                let mut fields = Vec::new();
                let mut unnamed_list: Option<bool> = None;
                while self.kind() != Tok::CloseBrace {
                    // Field prefixes in any order (upstream `parse_field_prefixes`:
                    // `using`, `#subtype`, `#soa_split`).
                    let (mut using, mut subtype, mut soa_split) = (false, false, None);
                    loop {
                        if self.kind() == Tok::Using {
                            self.advance();
                            using = true;
                        } else if self.kind() == Tok::Hash && self.peek(1).kind == Tok::Ident {
                            let n = self.peek(1);
                            match self.text(n) {
                                "subtype" => subtype = true,
                                "soa_split" => soa_split = Some(n.span),
                                _ => break,
                            }
                            self.advance();
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    // `struct{int, f32}` (M5.5): a list of types without names is a list of
                    // fields named `_`. The first entry decides for the whole list (upstream
                    // `parse_field_list`).
                    let unnamed = *unnamed_list.get_or_insert_with(|| !self.named_fields_ahead());
                    if unnamed {
                        let ty = self.type_expr()?;
                        let tag = self.field_tag()?;
                        let blank = Name { sym: self.f.names.intern("_"), span: self.espan(ty) };
                        fields.push(StructField { names: vec![blank], ty, using, subtype, soa_split, tag });
                        if self.kind() == Tok::Colon {
                            // Upstream read the entries as names: the first that is not an
                            // identifier is the error.
                            let bad = fields.iter().map(|f| f.ty).find(|&t| !matches!(self.f.exprs[t.0 as usize].kind, ExprKind::Ident(_))).unwrap_or(ty);
                            return self.syntax(self.espan(bad), "Expected an identifier");
                        }
                        if self.kind() == Tok::Comma {
                            self.advance();
                            continue;
                        }
                        break;
                    }
                    let mut names = vec![self.ident()?];
                    while self.kind() == Tok::Comma {
                        self.advance();
                        names.push(self.ident()?);
                    }
                    self.expect(Tok::Colon, "':'")?;
                    let ty = self.type_expr()?;
                    let tag = self.field_tag()?;
                    fields.push(StructField { names, ty, using, subtype, soa_split, tag });
                    if self.kind() == Tok::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.level -= 1;
                self.expect(Tok::CloseBrace, "'}'")?;
                TypeLit::Struct { fields, packed, raw_union, align, params, where_clauses, directives }
            }
            Tok::BitField => {
                let backing = self.type_expr()?;
                self.skip_newline_for_literal();
                self.expect(Tok::OpenBrace, "'{'")?;
                self.enter_parens();
                let mut fields = Vec::new();
                while self.kind() != Tok::CloseBrace {
                    let name = self.ident()?;
                    self.expect(Tok::Colon, "':'")?;
                    let ty = self.type_expr()?;
                    self.expect(Tok::Or, "'|'")?;
                    let width = self.expr()?;
                    let tag = self.field_tag()?;
                    fields.push(BitFieldField { name, ty, width, tag });
                    if self.kind() == Tok::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.level -= 1;
                self.expect(Tok::CloseBrace, "'}'")?;
                TypeLit::BitField { backing, fields }
            }
            Tok::Union => {
                let params = self.record_params()?;
                let (mut no_nil, mut shared_nil, mut align, mut directives) = (false, false, None, Vec::new());
                for (n, arg) in self.record_directives()? {
                    match (self.f.name(&n), arg) {
                        ("no_nil", None) => no_nil = true,
                        ("shared_nil", None) => shared_nil = true,
                        ("align", Some(a)) => align = Some(a),
                        _ => directives.push((n, arg)),
                    }
                }
                self.skip_newline_for_literal();
                let where_clauses = self.where_clauses()?;
                self.skip_newline_for_literal();
                self.expect(Tok::OpenBrace, "'{'")?;
                self.enter_parens();
                let mut variants = Vec::new();
                while self.kind() != Tok::CloseBrace {
                    variants.push(self.type_expr()?);
                    if self.kind() == Tok::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.level -= 1;
                self.expect(Tok::CloseBrace, "'}'")?;
                TypeLit::Union { variants, no_nil, shared_nil, align, params, where_clauses, directives }
            }
            Tok::Enum => {
                let base = if self.kind() != Tok::OpenBrace && !(self.kind() == Tok::Semicolon && self.cur().newline) { Some(self.type_expr()?) } else { None };
                self.skip_newline_for_literal();
                self.expect(Tok::OpenBrace, "'{'")?;
                self.enter_parens();
                let mut fields = Vec::new();
                while self.kind() != Tok::CloseBrace {
                    let n = self.ident()?;
                    let v = if self.kind() == Tok::Eq {
                        self.advance();
                        Some(self.expr()?)
                    } else {
                        None
                    };
                    fields.push((n, v));
                    if self.kind() == Tok::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.level -= 1;
                self.expect(Tok::CloseBrace, "'}'")?;
                TypeLit::Enum { base, fields }
            }
            Tok::BitSet => {
                self.expect(Tok::OpenBracket, "'['")?;
                self.enter_parens();
                let first = self.binary(3)?;
                let (elem, range) = if matches!(self.kind(), Tok::RangeHalf | Tok::RangeFull) {
                    let inclusive = self.advance().kind == Tok::RangeFull;
                    let hi = self.binary(3)?;
                    (None, Some((first, hi, inclusive)))
                } else {
                    (Some(first), None)
                };
                let underlying = if self.kind() == Tok::Semicolon {
                    self.advance();
                    Some(self.type_expr()?)
                } else {
                    None
                };
                self.level -= 1;
                self.expect(Tok::CloseBracket, "']'")?;
                TypeLit::BitSet { elem, range, underlying }
            }
            _ => unreachable!(),
        };
        self.f.type_lits.push(lit);
        let idx = self.f.type_lits.len() as u32 - 1;
        let span = t.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
        Ok(self.new_expr(span, ExprKind::TypeLit(idx)))
    }

    // ---------------------------------------------------------------- statements

    fn block(&mut self) -> PResult<Block> {
        let open = self.expect(Tok::OpenBrace, "'{'")?;
        let mark = self.s_stmts.len();
        self.nest_push()?;
        loop {
            match self.kind() {
                Tok::CloseBrace => break,
                Tok::Eof => return self.syntax(self.cur().span, "Expected '}', got end of file"),
                Tok::Semicolon => {
                    self.advance();
                }
                _ => {
                    let s = self.stmt()?;
                    self.s_stmts.push(s);
                    self.expect_semi()?;
                }
            }
        }
        self.nest_pop();
        let close = self.advance();
        let stmts = self.close_stmts(mark);
        Ok(Block { stmts, span: open.span.to(close.span) })
    }

    /// Body of `if`/`for`/`switch`: a block, or `do stmt` on the same line.
    fn body(&mut self) -> PResult<Block> {
        if self.kind() == Tok::Do {
            let d = self.advance();
            if self.kind() == Tok::Semicolon && self.cur().newline {
                return self.syntax(d.span, "Expected a statement on the same line after 'do'");
            }
            let s = self.stmt()?;
            let span = d.span.to(self.sspan(s));
            let stmts = self.f.push_list([s]);
            return Ok(Block { stmts, span });
        }
        self.skip_newline_for_literal();
        self.block()
    }

    fn stmt(&mut self) -> PResult<StmtId> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return self.too_deep(self.cur().span);
        }
        self.nest_push()?;
        let r = self.stmt_inner();
        self.nest_pop();
        self.depth -= 1;
        r
    }

    fn stmt_inner(&mut self) -> PResult<StmtId> {
        let t = self.cur();
        match t.kind {
            Tok::OpenBrace => {
                // The block is both the statement and its body: one level (upstream).
                self.nest -= 1;
                let b = self.block();
                self.nest += 1;
                let b = b?;
                Ok(self.new_stmt(b.span, StmtKind::Block(b)))
            }
            Tok::If => self.if_stmt(),
            Tok::For => self.for_stmt(None),
            Tok::Switch => self.switch_stmt(None),
            Tok::Return => {
                self.advance();
                // Upstream `parse_return_stmt`: a trailing comma before the end is allowed.
                let mark = self.s_exprs.len();
                while !matches!(self.kind(), Tok::Semicolon | Tok::CloseBrace | Tok::Eof) {
                    let e = self.expr()?;
                    self.s_exprs.push(e);
                    if self.kind() != Tok::Comma {
                        break;
                    }
                    self.advance();
                }
                let values = self.close_exprs(mark);
                let span = t.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
                Ok(self.new_stmt(span, StmtKind::Return(values)))
            }
            Tok::Defer => {
                self.advance();
                let s = self.stmt()?;
                let span = t.span.to(self.sspan(s));
                Ok(self.new_stmt(span, StmtKind::Defer(s)))
            }
            Tok::Hash if self.peek(1).kind == Tok::Ident && self.text(self.peek(1)) == "partial" && self.peek(2).kind == Tok::Switch => {
                self.advance();
                self.advance();
                let s = self.switch_stmt(None)?;
                self.set_partial(s);
                Ok(s)
            }
            // `#partial label: switch` (M5.5: `core:text/regex`; upstream parses the directive,
            // then the labelled statement).
            Tok::Hash
                if self.peek(1).kind == Tok::Ident
                    && self.text(self.peek(1)) == "partial"
                    && self.peek(2).kind == Tok::Ident
                    && self.peek(3).kind == Tok::Colon
                    && self.peek(4).kind == Tok::Switch =>
            {
                self.advance();
                self.advance();
                let label = self.ident()?;
                self.advance();
                let s = self.switch_stmt(Some(label))?;
                self.set_partial(s);
                Ok(s)
            }
            Tok::Break | Tok::Continue => {
                self.advance();
                let label = if self.kind() == Tok::Ident { Some(self.ident()?) } else { None };
                let kind = if t.kind == Tok::Break { StmtKind::Break(label) } else { StmtKind::Continue(label) };
                Ok(self.new_stmt(t.span, kind))
            }
            Tok::Fallthrough => {
                self.advance();
                Ok(self.new_stmt(t.span, StmtKind::Fallthrough))
            }
            Tok::When => self.when_stmt(),
            Tok::Using => {
                self.advance();
                if self.kind() == Tok::Ident && self.peek(1).kind == Tok::Colon {
                    return self.unsupported(t.span, "'using' declarations");
                }
                let list = self.expr_list()?;
                let span = t.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
                Ok(self.new_stmt(span, StmtKind::Using(list)))
            }
            Tok::Hash if self.peek(1).kind == Tok::Ident => {
                let d = self.text(self.peek(1));
                match d {
                    "bounds_check" | "no_bounds_check" => {
                        let on = d == "bounds_check";
                        self.advance();
                        let tag = self.advance();
                        let stmt = self.stmt()?;
                        // The statements the directive applies to (upstream
                        // `parse_check_directive_for_statement`, M6.5).
                        let mut k = &self.f.stmts[stmt.index()].kind;
                        while let StmtKind::Labeled { stmt: inner, .. } | StmtKind::Attributed { stmt: inner, .. } = k {
                            k = &self.f.stmts[inner.index()].kind;
                        }
                        match k {
                            StmtKind::Block(_)
                            | StmtKind::If { .. }
                            | StmtKind::When { .. }
                            | StmtKind::For { .. }
                            | StmtKind::ForRange { .. }
                            | StmtKind::ForIn { .. }
                            | StmtKind::Unroll(..)
                            | StmtKind::Switch { .. }
                            | StmtKind::TypeSwitch { .. }
                            | StmtKind::Return(_)
                            | StmtKind::Defer(_)
                            | StmtKind::Assign { .. }
                            | StmtKind::Var { .. } => {}
                            StmtKind::Const { .. } | StmtKind::LocalDecl(_) => {
                                return self
                                    .syntax(tag.span, format!("#{d} may only be applied to a variable declaration, and not a constant value declaration"));
                            }
                            _ => return self.syntax(tag.span, check_directive_msg(d)),
                        }
                        let span = t.span.to(self.sspan(stmt));
                        Ok(self.new_stmt(span, StmtKind::BoundsCheck { on, stmt }))
                    }
                    "reverse" => {
                        self.advance();
                        self.advance();
                        let s = self.stmt()?;
                        match &mut self.f.stmts[s.index()].kind {
                            StmtKind::ForIn { reverse, .. } => *reverse = true,
                            _ => return self.syntax(t.span, "#reverse can only be applied to a 'for in' loop"),
                        }
                        Ok(s)
                    }
                    "unroll" => {
                        self.advance();
                        self.advance();
                        // `#unroll(N)` (M5.5): how many iterations to unroll, which does not
                        // change the loop's meaning; M7.5: kept, as it allows a slice or a
                        // dynamic array.
                        let mut count = None;
                        if self.kind() == Tok::OpenParen {
                            self.advance();
                            self.enter_parens();
                            count = Some(self.expr()?);
                            self.level -= 1;
                            self.expect(Tok::CloseParen, "')'")?;
                        }
                        let s = self.stmt()?;
                        let span = t.span.to(self.sspan(s));
                        Ok(self.new_stmt(span, StmtKind::Unroll(s, count)))
                    }
                    // `#type_assert`/`#no_type_assert` (M5): Vili keeps every type assertion's
                    // check, as it keeps every bounds check (a documented deviation that only
                    // matters when the assertion fails, which upstream leaves undefined with
                    // `#no_type_assert`), so the directive marks nothing.
                    "type_assert" | "no_type_assert" => {
                        self.advance();
                        self.advance();
                        self.stmt()
                    }
                    _ => self.simple_stmt(),
                }
            }
            Tok::At => {
                let attrs = self.attributes()?;
                let stmt = self.stmt()?;
                let attrs = self.f.push_list(attrs);
                let span = t.span.to(self.sspan(stmt));
                Ok(self.new_stmt(span, StmtKind::Attributed { attrs, stmt }))
            }
            Tok::Foreign => {
                let d = self.foreign_decl()?;
                self.f.local_decls.push(d);
                let idx = self.f.local_decls.len() as u32 - 1;
                let span = t.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
                Ok(self.new_stmt(span, StmtKind::LocalDecl(idx)))
            }
            Tok::Ident if self.peek(1).kind == Tok::Colon => {
                let after = self.peek(2).kind;
                if matches!(after, Tok::For | Tok::Switch) {
                    let label = self.ident()?;
                    self.advance();
                    if after == Tok::For { self.for_stmt(Some(label)) } else { self.switch_stmt(Some(label)) }
                } else if after == Tok::Hash && self.peek(3).kind == Tok::Ident && self.text(self.peek(3)) == "partial" && self.peek(4).kind == Tok::Switch {
                    let label = self.ident()?;
                    self.advance();
                    self.advance();
                    self.advance();
                    let s = self.switch_stmt(Some(label))?;
                    self.set_partial(s);
                    Ok(s)
                } else if after == Tok::Hash && self.peek(3).kind == Tok::Ident && self.text(self.peek(3)) == "reverse" {
                    // `label: #reverse for ...` (M5.5; upstream does not allow a label before `#unroll`).
                    let label = self.ident()?;
                    self.advance();
                    let s = self.stmt()?;
                    let inner = match self.f.stmts[s.index()].kind {
                        StmtKind::Unroll(x, _) => x,
                        _ => s,
                    };
                    match &mut self.f.stmts[inner.index()].kind {
                        StmtKind::For { label: l, .. } | StmtKind::ForRange { label: l, .. } | StmtKind::ForIn { label: l, .. } => *l = Some(label),
                        _ => return self.syntax(t.span, "Expected a 'for' loop after the label"),
                    }
                    Ok(s)
                } else if matches!(after, Tok::If | Tok::OpenBrace) {
                    let label = self.ident()?;
                    self.advance();
                    let stmt = self.stmt()?;
                    let span = t.span.to(self.sspan(stmt));
                    Ok(self.new_stmt(span, StmtKind::Labeled { label, stmt }))
                } else {
                    self.simple_stmt()
                }
            }
            _ => self.simple_stmt(),
        }
    }

    /// `when cond { ... } [else when ... | else { ... }]` inside a procedure (at `when`).
    fn when_stmt(&mut self) -> PResult<StmtId> {
        let kw = self.expect(Tok::When, "'when'")?;
        let cond = self.header(|p| p.expr())?;
        let then_ = self.body()?;
        if self.cur().kind == Tok::Semicolon && self.cur().newline && self.peek(1).kind == Tok::Else {
            self.skip_newline_for_literal();
        }
        let else_ = if self.kind() == Tok::Else {
            self.advance();
            if self.kind() == Tok::When {
                self.depth += 1;
                if self.depth > MAX_NESTING {
                    return self.too_deep(self.cur().span);
                }
                self.nest_push()?;
                let r = self.when_stmt();
                self.nest_pop();
                self.depth -= 1;
                Some(r?)
            } else {
                let b = self.body()?;
                Some(self.new_stmt(b.span, StmtKind::Block(b)))
            }
        } else {
            None
        };
        let span = kw.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
        Ok(self.new_stmt(span, StmtKind::When { cond, then_, else_ }))
    }

    fn set_partial(&mut self, s: StmtId) {
        match &mut self.f.stmts[s.index()].kind {
            StmtKind::Switch { partial, .. } | StmtKind::TypeSwitch { partial, .. } => *partial = true,
            _ => unreachable!(),
        }
    }

    /// Parse a control-statement header: a `{` after an operand ends it.
    fn header<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        let saved = self.no_compound.replace(self.level);
        let r = f(self);
        self.no_compound = saved;
        r
    }

    fn simple_stmt(&mut self) -> PResult<StmtId> {
        let (span, kind) = self.simple_stmt_parts()?;
        Ok(self.new_stmt(span, kind))
    }

    /// A simple statement not yet added to the arena: `if`/`for`/`switch` headers use a bare
    /// expression statement as their condition or tag instead.
    fn simple_stmt_parts(&mut self) -> PResult<(Span, StmtKind)> {
        let start = self.cur().span;
        let mark = self.s_exprs.len();
        self.expr_list_open()?;
        let t = self.cur();
        let end = |p: &Self| start.to(Span::new(p.prev_end() as usize, p.prev_end() as usize));
        let assign_op = match t.kind {
            Tok::Eq => Some(None),
            Tok::AddEq => Some(Some(BinaryOp::Add)),
            Tok::SubEq => Some(Some(BinaryOp::Sub)),
            Tok::MulEq => Some(Some(BinaryOp::Mul)),
            Tok::QuoEq => Some(Some(BinaryOp::Quo)),
            Tok::ModEq => Some(Some(BinaryOp::Mod)),
            Tok::ModModEq => Some(Some(BinaryOp::ModMod)),
            Tok::AndEq => Some(Some(BinaryOp::And)),
            Tok::OrEq => Some(Some(BinaryOp::Or)),
            Tok::XorEq => Some(Some(BinaryOp::Xor)),
            Tok::AndNotEq => Some(Some(BinaryOp::AndNot)),
            Tok::ShlEq => Some(Some(BinaryOp::Shl)),
            Tok::ShrEq => Some(Some(BinaryOp::Shr)),
            Tok::CmpAndEq => Some(Some(BinaryOp::CmpAnd)),
            Tok::CmpOrEq => Some(Some(BinaryOp::CmpOr)),
            _ => None,
        };
        if let Some(op) = assign_op {
            let lhs = self.close_exprs(mark);
            self.advance();
            let rhs = self.expr_list()?;
            return Ok((end(self), StmtKind::Assign { lhs, op, op_span: t.span, rhs }));
        }
        match t.kind {
            Tok::Colon => {
                let nmark = self.s_names.len();
                for i in mark..self.s_exprs.len() {
                    let e = self.f.expr(self.s_exprs[i]);
                    match e.kind {
                        ExprKind::Ident(sym) => self.s_names.push(Name { sym, span: e.span }),
                        _ => return self.syntax(e.span, "Expected an identifier on the left of a declaration"),
                    }
                }
                self.s_exprs.truncate(mark);
                let names = self.f.push_list(self.s_names[nmark..].iter().copied());
                self.s_names.truncate(nmark);
                self.advance();
                let (is_const, ty) = match self.kind() {
                    Tok::Eq => (false, None),
                    Tok::Colon => (true, None),
                    _ => {
                        let ty = self.type_expr()?;
                        match self.kind() {
                            Tok::Colon => (true, Some(ty)),
                            _ => (false, Some(ty)),
                        }
                    }
                };
                let mut values = ExprList::EMPTY;
                if matches!(self.kind(), Tok::Eq | Tok::Colon) {
                    self.advance();
                    values = self.expr_list()?;
                }
                let kind = if is_const { StmtKind::Const { names, ty, values } } else { StmtKind::Var { names, ty, values } };
                Ok((end(self), kind))
            }
            Tok::Increment | Tok::Decrement => self.syntax(t.span, "The '++' and '--' operators are not allowed in Odin"),
            _ => {
                if self.s_exprs.len() - mark > 1 {
                    return self.syntax(self.espan(self.s_exprs[mark + 1]), "Expected 1 expression");
                }
                let e = self.s_exprs[mark];
                self.s_exprs.truncate(mark);
                Ok((self.espan(e), StmtKind::Expr(e)))
            }
        }
    }

    fn if_stmt(&mut self) -> PResult<StmtId> {
        let kw = self.expect(Tok::If, "'if'")?;
        let (init, cond) = self.header(|p| {
            let (fspan, fkind) = p.simple_stmt_parts()?;
            if p.kind() == Tok::Semicolon && !p.cur().newline {
                p.advance();
                let init = p.new_stmt(fspan, fkind);
                Ok((Some(init), p.expr()?))
            } else {
                match fkind {
                    StmtKind::Expr(e) => Ok((None, e)),
                    _ => p.syntax(fspan, "Expected a boolean expression as the 'if' condition"),
                }
            }
        })?;
        let then_ = self.body()?;
        // Only `else` may continue an `if` on the next line. Upstream also skips the newline
        // before a `{` there, but then starts a new statement; keeping the newline keeps that
        // `{` a separate block statement here.
        if self.cur().kind == Tok::Semicolon && self.cur().newline && self.peek(1).kind == Tok::Else {
            self.skip_newline_for_literal();
        }
        let else_ = if self.kind() == Tok::Else {
            self.advance();
            if self.kind() == Tok::If {
                // An `else if` chain nests in the AST (and in every pass that walks it, and in
                // its recursive drop), so each link counts against the nesting limit.
                self.depth += 1;
                if self.depth > MAX_NESTING {
                    return self.too_deep(self.cur().span);
                }
                self.nest_push()?;
                let r = self.if_stmt();
                self.nest_pop();
                self.depth -= 1;
                Some(r?)
            } else {
                let b = self.body()?;
                Some(self.new_stmt(b.span, StmtKind::Block(b)))
            }
        } else {
            None
        };
        let span = kw.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
        Ok(self.new_stmt(span, StmtKind::If { init, cond, then_, else_ }))
    }

    fn range_after(&mut self, lo: ExprId) -> PResult<(ExprId, ExprId, bool)> {
        let t = self.cur();
        let inclusive = match t.kind {
            Tok::RangeHalf => false,
            Tok::RangeFull => true,
            Tok::Ellipsis => return self.syntax(t.span, "'..' is not a valid range operator; use '..<' or '..='"),
            _ => return self.unsupported(self.espan(lo), "iterating over values other than integer ranges"),
        };
        self.advance();
        let hi = self.binary(3)?;
        Ok((lo, hi, inclusive))
    }

    fn for_stmt(&mut self, label: Option<Name>) -> PResult<StmtId> {
        let saved = self.no_compound.replace(self.level);
        let r = self.for_stmt_inner(label);
        self.no_compound = saved;
        r
    }

    fn for_stmt_inner(&mut self, label: Option<Name>) -> PResult<StmtId> {
        let kw = self.expect(Tok::For, "'for'")?;
        let fin = |p: &Self| kw.span.to(Span::new(p.prev_end() as usize, p.prev_end() as usize));
        if self.kind() == Tok::OpenBrace {
            self.no_compound = None;
            let body = self.block()?;
            let span = fin(self);
            return Ok(self.new_stmt(span, StmtKind::For { label, init: None, cond: None, post: None, body }));
        }
        // Range loop: `for x in a..<b`, `for in a..<b`, `for a, &b, c in x`: identifiers (any
        // number; the checker limits them, as upstream), each possibly `&`, then `in`.
        let is_range = self.kind() == Tok::In || {
            let mut k = 0;
            loop {
                if self.peek(k).kind == Tok::And {
                    k += 1;
                }
                if self.peek(k).kind != Tok::Ident {
                    break false;
                }
                match self.peek(k + 1).kind {
                    Tok::In => break true,
                    Tok::Comma => k += 2,
                    _ => break false,
                }
            }
        };
        if is_range {
            return self.range_loop(kw.span, label);
        }
        let mut init = None;
        if self.kind() != Tok::Semicolon {
            let (sspan, skind) = self.simple_stmt_parts()?;
            if self.kind() != Tok::Semicolon || self.cur().newline {
                // `for cond { ... }`
                let cond = match skind {
                    StmtKind::Expr(e) => e,
                    _ => return self.syntax(sspan, "Expected a boolean expression as the 'for' condition"),
                };
                self.no_compound = None;
                let body = self.body()?;
                let span = fin(self);
                return Ok(self.new_stmt(span, StmtKind::For { label, init: None, cond: Some(cond), post: None, body }));
            }
            init = Some(self.new_stmt(sspan, skind));
        }
        self.expect(Tok::Semicolon, "';'")?;
        // `for init; x in y { }` and `for init; x, y in z { }` (upstream `parse_for_stmt`;
        // M5): a range loop whose own scope starts with `init`, kept as a block holding the
        // initial statement and the loop.
        if let Some(init) = init
            && self.kind() == Tok::Ident
            && matches!(self.peek(1).kind, Tok::In | Tok::Comma)
        {
            let lp = self.range_loop(kw.span, label)?;
            let span = fin(self);
            let stmts = self.f.push_list([init, lp]);
            return Ok(self.new_stmt(span, StmtKind::Block(Block { stmts, span })));
        }
        let cond = if self.kind() == Tok::Semicolon { None } else { Some(self.expr()?) };
        self.expect(Tok::Semicolon, "';'")?;
        let post = if self.kind() == Tok::OpenBrace { None } else { Some(self.simple_stmt()?) };
        self.no_compound = None;
        let body = self.body()?;
        let span = fin(self);
        Ok(self.new_stmt(span, StmtKind::For { label, init, cond, post, body }))
    }

    /// The range part of a `for` statement, from its first loop variable (or `in`).
    fn range_loop(&mut self, kw_span: Span, label: Option<Name>) -> PResult<StmtId> {
        let fin = |p: &Self| kw_span.to(Span::new(p.prev_end() as usize, p.prev_end() as usize));
        let by_ref = if self.kind() == Tok::And {
            self.advance();
            true
        } else {
            false
        };
        let var = if self.kind() == Tok::Ident { Some(self.ident()?) } else { None };
        let mut second_ref = false;
        let mut second = None;
        let mut extra = Vec::new();
        while self.kind() == Tok::Comma {
            self.advance();
            let r = if self.kind() == Tok::And {
                self.advance();
                true
            } else {
                false
            };
            let n = self.ident()?;
            if second.is_none() {
                second = Some(n);
                second_ref = r;
            } else {
                extra.push(n);
            }
        }
        self.expect(Tok::In, "'in'")?;
        let lo = self.binary(3)?;
        if !matches!(self.kind(), Tok::RangeHalf | Tok::RangeFull | Tok::Ellipsis) {
            // `for v in x` / `for v, i in x`: iteration over a value.
            let mut names = Vec::new();
            match (var, second) {
                (Some(v), Some(i)) => names.extend([v, i]),
                (Some(v), None) => names.push(v),
                (None, _) => {}
            }
            names.extend(extra);
            let vals = self.f.push_list(names);
            self.no_compound = None;
            let body = self.body()?;
            let span = fin(self);
            return Ok(self.new_stmt(span, StmtKind::ForIn { label, vals, by_ref, second_ref, x: lo, body, reverse: false }));
        }
        // Upstream's checker limit (`check_range_stmt`), reported here since the interval
        // form is not checked further: at the first identifier too many.
        if let Some(n) = extra.first() {
            return Err(Diag::new(n.span, Category::ArgCount, format!("Expected a maximum of 2 identifiers, got {}", 2 + extra.len())));
        }
        if by_ref || second_ref {
            return self.unsupported(kw_span, "by-reference interval loops");
        }
        let (lo, hi, inclusive) = self.range_after(lo)?;
        self.no_compound = None;
        let body = self.body()?;
        let span = fin(self);
        Ok(self.new_stmt(span, StmtKind::ForRange { label, var, index: second, lo, hi, inclusive, body }))
    }

    fn switch_stmt(&mut self, label: Option<Name>) -> PResult<StmtId> {
        let kw = self.expect(Tok::Switch, "'switch'")?;
        let mut init = None;
        let mut tag = None;
        let mut type_switch = None;
        let saved = self.no_compound.replace(self.level);
        if self.kind() != Tok::OpenBrace {
            let by_ref = self.kind() == Tok::And && self.peek(1).kind == Tok::Ident && self.peek(2).kind == Tok::In;
            if by_ref || (self.kind() == Tok::Ident && self.peek(1).kind == Tok::In) {
                if by_ref {
                    self.advance();
                }
                let var = self.ident()?;
                self.advance();
                let x = self.expr()?;
                type_switch = Some((var, by_ref, x));
            } else {
                let (sspan, skind) = self.simple_stmt_parts()?;
                if self.kind() == Tok::Semicolon && !self.cur().newline {
                    self.advance();
                    init = Some(self.new_stmt(sspan, skind));
                    if self.kind() != Tok::OpenBrace {
                        tag = Some(self.expr()?);
                    }
                } else {
                    match skind {
                        StmtKind::Expr(e) => tag = Some(e),
                        _ => return self.syntax(sspan, "Expected an expression as the 'switch' tag"),
                    }
                }
            }
        }
        self.no_compound = saved;
        self.skip_newline_for_literal();
        self.expect(Tok::OpenBrace, "'{'")?;
        let cmark = self.s_clauses.len();
        // The clause list and each clause are a level deeper (upstream).
        self.nest_push()?;
        loop {
            match self.kind() {
                Tok::CloseBrace => {
                    self.nest_pop();
                    self.advance();
                    break;
                }
                Tok::Semicolon => {
                    self.advance();
                }
                Tok::Case => {
                    self.nest_push()?;
                    let ct = self.advance();
                    let imark = self.s_items.len();
                    while self.kind() != Tok::Colon {
                        if type_switch.is_some() {
                            let ty = self.type_expr()?;
                            self.s_items.push(CaseItem::Single(ty));
                            if self.kind() == Tok::Comma {
                                self.advance();
                                continue;
                            }
                            break;
                        }
                        let lo = self.binary(3)?;
                        if matches!(self.kind(), Tok::RangeHalf | Tok::RangeFull | Tok::Ellipsis) {
                            let (lo, hi, inclusive) = self.range_after(lo)?;
                            self.s_items.push(CaseItem::Range { lo, hi, inclusive });
                        } else {
                            self.s_items.push(CaseItem::Single(lo));
                        }
                        if self.kind() == Tok::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect(Tok::Colon, "':' after case")?;
                    let items = self.f.push_list(self.s_items[imark..].iter().copied());
                    self.s_items.truncate(imark);
                    let smark = self.s_stmts.len();
                    loop {
                        match self.kind() {
                            Tok::Case | Tok::CloseBrace | Tok::Eof => break,
                            Tok::Semicolon => {
                                self.advance();
                            }
                            _ => {
                                let st = self.stmt()?;
                                self.s_stmts.push(st);
                                self.expect_semi()?;
                            }
                        }
                    }
                    let body = self.close_stmts(smark);
                    self.s_clauses.push(CaseClause { items, body, span: ct.span });
                    self.nest_pop();
                }
                _ => {
                    let t = self.cur();
                    return self.syntax(t.span, format!("Expected 'case', got {}", token_desc(&t, self.src)));
                }
            }
        }
        let clauses = self.f.push_list(self.s_clauses[cmark..].iter().copied());
        self.s_clauses.truncate(cmark);
        let span = kw.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
        if let Some((var, by_ref, x)) = type_switch {
            return Ok(self.new_stmt(span, StmtKind::TypeSwitch { label, var, by_ref, x, clauses, partial: false }));
        }
        Ok(self.new_stmt(span, StmtKind::Switch { label, init, tag, clauses, partial: false }))
    }

    // ---------------------------------------------------------------- expressions

    /// Parse `expr {, expr}` onto the expression scratch stack (the caller closes it).
    fn expr_list_open(&mut self) -> PResult<()> {
        let e = self.expr()?;
        self.s_exprs.push(e);
        while self.kind() == Tok::Comma {
            self.advance();
            let e = self.expr()?;
            self.s_exprs.push(e);
        }
        Ok(())
    }

    fn expr_list(&mut self) -> PResult<ExprList> {
        let mark = self.s_exprs.len();
        self.expr_list_open()?;
        Ok(self.close_exprs(mark))
    }

    pub fn expr(&mut self) -> PResult<ExprId> {
        let e = self.binary(1)?;
        if self.heights[e.index()] > MAX_EXPR_HEIGHT {
            return self.too_deep(self.espan(e));
        }
        Ok(e)
    }

    fn precedence(&self, k: Tok) -> i32 {
        match k {
            Tok::Question | Tok::If | Tok::When | Tok::OrElse => 1,
            Tok::CmpOr => 3,
            Tok::CmpAnd => 4,
            Tok::CmpEq | Tok::NotEq | Tok::Lt | Tok::Gt | Tok::LtEq | Tok::GtEq => 5,
            Tok::In | Tok::NotIn | Tok::Add | Tok::Sub | Tok::Or | Tok::Xor => 6,
            Tok::Mul | Tok::Quo | Tok::Mod | Tok::ModMod | Tok::And | Tok::AndNot | Tok::Shl | Tok::Shr => 7,
            _ => 0,
        }
    }

    /// Upstream `parse_binary_expr`: each operator makes a node above everything parsed so
    /// far, so a chain is as deep as it is long.
    fn binary(&mut self, prec_in: i32) -> PResult<ExprId> {
        let outer = self.peak;
        self.peak = self.nest;
        let mut x = self.unary()?;
        let mut chain = self.peak;
        loop {
            let t = self.cur();
            let prec = self.precedence(t.kind);
            if prec == 0 || prec < prec_in {
                break;
            }
            self.nest += 1;
            self.peak = self.nest;
            x = self.binary_step(x, t, prec)?;
            self.nest -= 1;
            chain = (chain + 1).max(self.peak);
            self.nest_check(chain, t.span)?;
        }
        self.peak = outer.max(chain);
        Ok(x)
    }

    /// One operator of `binary` (at the operator `t`), applied to `x`.
    fn binary_step(&mut self, x: ExprId, t: Token, prec: i32) -> PResult<ExprId> {
        match t.kind {
            Tok::Question => {
                self.advance();
                let a = self.expr()?;
                self.expect(Tok::Colon, "':' in ternary expression")?;
                let b = self.expr()?;
                let span = self.espan(x).to(self.espan(b));
                return Ok(self.new_expr(span, ExprKind::Ternary { cond: x, then_: a, else_: b }));
            }
            Tok::If => {
                self.advance();
                let cond = self.expr()?;
                self.expect(Tok::Else, "'else' in ternary expression")?;
                let b = self.expr()?;
                let span = self.espan(x).to(self.espan(b));
                return Ok(self.new_expr(span, ExprKind::Ternary { cond, then_: x, else_: b }));
            }
            Tok::When => {
                self.advance();
                let cond = self.expr()?;
                self.expect(Tok::Else, "'else' in 'when' ternary expression")?;
                let b = self.expr()?;
                let span = self.espan(x).to(self.espan(b));
                return Ok(self.new_expr(span, ExprKind::WhenTernary { cond, then_: x, else_: b }));
            }
            Tok::OrElse => {
                self.advance();
                let y = self.binary(prec + 1)?;
                let span = self.espan(x).to(self.espan(y));
                return Ok(self.new_expr(span, ExprKind::OrElse { x, y }));
            }
            _ => {}
        }
        let op = match t.kind {
            Tok::CmpOr => BinaryOp::CmpOr,
            Tok::CmpAnd => BinaryOp::CmpAnd,
            Tok::CmpEq => BinaryOp::Eq,
            Tok::NotEq => BinaryOp::NotEq,
            Tok::Lt => BinaryOp::Lt,
            Tok::Gt => BinaryOp::Gt,
            Tok::LtEq => BinaryOp::LtEq,
            Tok::GtEq => BinaryOp::GtEq,
            Tok::Add => BinaryOp::Add,
            Tok::Sub => BinaryOp::Sub,
            Tok::Or => BinaryOp::Or,
            Tok::Xor => BinaryOp::Xor,
            Tok::Mul => BinaryOp::Mul,
            Tok::Quo => BinaryOp::Quo,
            Tok::Mod => BinaryOp::Mod,
            Tok::ModMod => BinaryOp::ModMod,
            Tok::And => BinaryOp::And,
            Tok::AndNot => BinaryOp::AndNot,
            Tok::Shl => BinaryOp::Shl,
            Tok::Shr => BinaryOp::Shr,
            Tok::In => BinaryOp::In,
            Tok::NotIn => BinaryOp::NotIn,
            _ => unreachable!(),
        };
        self.advance();
        let y = self.binary(prec + 1)?;
        let span = self.espan(x).to(self.espan(y));
        Ok(self.new_expr(span, ExprKind::Binary { op, op_span: t.span, l: x, r: y }))
    }

    fn unary(&mut self) -> PResult<ExprId> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return self.too_deep(self.cur().span);
        }
        self.nest_push()?;
        let r = self.unary_inner();
        self.nest_pop();
        self.depth -= 1;
        r
    }

    /// An operand and its postfix chain (upstream `parse_operand` + `parse_atom_expr`, with
    /// the peak saved as in `parse_unary_expr`).
    fn operand_chain(&mut self, operand: impl FnOnce(&mut Self) -> PResult<ExprId>) -> PResult<ExprId> {
        let outer = self.peak;
        self.peak = self.nest;
        let x = operand(self)?;
        let x = self.postfix(x)?;
        self.peak = self.peak.max(outer);
        Ok(x)
    }

    fn unary_inner(&mut self) -> PResult<ExprId> {
        let t = self.cur();
        let op = match t.kind {
            Tok::Add => Some(UnaryOp::Pos),
            Tok::Sub => Some(UnaryOp::Neg),
            Tok::Not => Some(UnaryOp::Not),
            Tok::Xor => Some(UnaryOp::BitNot),
            // `**` (adjacent) is `expand_values`; a lone `*` is parsed for the checker's
            // error (upstream `parse_unary_expr`).
            Tok::Mul if self.peek(1).kind == Tok::Mul && self.peek(1).span.lo == t.span.hi => Some(UnaryOp::ExpandValues),
            Tok::Mul => Some(UnaryOp::CDeref),
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
            if op == UnaryOp::ExpandValues {
                self.advance();
            }
            let x = self.unary()?;
            let span = t.span.to(self.espan(x));
            return Ok(self.new_expr(span, ExprKind::Unary { op, x }));
        }
        match t.kind {
            Tok::And => {
                self.advance();
                let x = self.unary()?;
                let span = t.span.to(self.espan(x));
                return Ok(self.new_expr(span, ExprKind::AddrOf(x)));
            }
            Tok::Caret => {
                // `^T` in expression position is a pointer type (e.g. `^int(nil)`, `size_of(^T)`).
                return self.operand_chain(|p| p.type_operand());
            }
            Tok::Transmute => {
                self.advance();
                self.expect(Tok::OpenParen, "'(' after transmute")?;
                self.enter_parens();
                let ty = self.type_expr()?;
                self.level -= 1;
                self.expect(Tok::CloseParen, "')'")?;
                let x = self.unary()?;
                let span = t.span.to(self.espan(x));
                return Ok(self.new_expr(span, ExprKind::Transmute { ty, x }));
            }
            Tok::Cast => {
                self.advance();
                self.expect(Tok::OpenParen, "'(' after cast")?;
                self.enter_parens();
                let ty = self.type_expr()?;
                self.level -= 1;
                self.expect(Tok::CloseParen, "')'")?;
                let x = self.unary()?;
                let span = t.span.to(self.espan(x));
                return Ok(self.new_expr(span, ExprKind::Cast { ty, x }));
            }
            Tok::AutoCast => {
                self.advance();
                let x = self.unary()?;
                let span = t.span.to(self.espan(x));
                return Ok(self.new_expr(span, ExprKind::AutoCast(x)));
            }
            _ => {}
        }
        self.operand_chain(|p| p.primary())
    }

    fn compound_allowed(&self) -> bool {
        self.no_compound.is_none_or(|l| self.level > l)
    }

    /// `{ elem, name = value, ... }` after an optional type (at `{`).
    fn compound(&mut self, ty: Option<ExprId>, start: Span) -> PResult<ExprId> {
        self.expect(Tok::OpenBrace, "'{'")?;
        self.enter_parens();
        let saved = self.no_compound.take();
        let mark = self.s_exprs.len();
        // The elements count one level further in (upstream `parse_literal_value`).
        let elems_nest = self.kind() != Tok::CloseBrace;
        if elems_nest {
            self.nest_push()?;
        }
        while self.kind() != Tok::CloseBrace {
            let mut e = self.expr()?;
            if matches!(self.kind(), Tok::RangeHalf | Tok::RangeFull) {
                let inclusive = self.advance().kind == Tok::RangeFull;
                let hi = self.expr()?;
                let span = self.espan(e).to(self.espan(hi));
                e = self.new_expr(span, ExprKind::RangeKey { lo: e, hi, inclusive });
            }
            let e = if self.kind() == Tok::Eq {
                self.advance();
                let v = self.expr()?;
                let span = self.espan(e).to(self.espan(v));
                self.new_expr(span, ExprKind::FieldValue { field: e, value: v })
            } else {
                e
            };
            self.s_exprs.push(e);
            if self.kind() == Tok::Comma {
                self.advance();
            } else {
                break;
            }
        }
        if elems_nest {
            self.nest_pop();
        }
        self.no_compound = saved;
        self.level -= 1;
        let close = self.expect(Tok::CloseBrace, "'}'")?;
        let elems = self.close_exprs(mark);
        Ok(self.new_expr(start.to(close.span), ExprKind::Compound { ty, elems }))
    }

    fn unparen_kind(&self, mut x: ExprId) -> ExprKind {
        while let ExprKind::Paren(inner) = self.f.expr(x).kind {
            x = inner;
        }
        self.f.expr(x).kind
    }

    /// Upstream `parse_atom_expr`: each step wraps the operand in a new node, one level
    /// above everything parsed so far.
    fn postfix(&mut self, mut x: ExprId) -> PResult<ExprId> {
        let mut chain = self.peak;
        loop {
            self.peak = self.nest;
            let prev = x;
            x = match self.postfix_step(x)? {
                Some(next) => next,
                None => break,
            };
            if x != prev {
                chain = (chain + 1).max(self.peak);
                self.nest_check(chain, self.espan(x))?;
            }
        }
        self.peak = chain;
        Ok(x)
    }

    /// One postfix step on `x`, or `None` at the end of the chain.
    fn postfix_step(&mut self, mut x: ExprId) -> PResult<Option<ExprId>> {
        {
            match self.kind() {
                // Upstream `is_literal_type` looks through parentheses (M5.5:
                // `&([dynamic]string){}` in `core:encoding/csv`).
                Tok::OpenBrace
                    if self.compound_allowed()
                        && matches!(
                            self.unparen_kind(x),
                            ExprKind::Ident(_)
                                | ExprKind::Selector { .. }
                                | ExprKind::Call { .. }
                                | ExprKind::ArrayType { .. }
                                | ExprKind::SliceType(_)
                                | ExprKind::DynArrayType(_)
                                | ExprKind::FixedDynArrayType { .. }
                                | ExprKind::MapType { .. }
                                | ExprKind::MatrixType { .. }
                                | ExprKind::MultiPointerType(_)
                                | ExprKind::TypeDirective { .. }
                                | ExprKind::TypeLit(_)
                        ) =>
                {
                    let span = self.espan(x);
                    x = self.compound(Some(x), span)?;
                }
                Tok::OpenParen => {
                    x = self.call_args(x)?;
                }
                Tok::OrReturn => {
                    let t = self.advance();
                    let span = self.espan(x).to(t.span);
                    x = self.new_expr(span, ExprKind::OrReturn(x));
                }
                Tok::OrBreak | Tok::OrContinue => {
                    let t = self.advance();
                    let label = if self.kind() == Tok::Ident { Some(self.ident()?) } else { None };
                    let span = self.espan(x).to(t.span);
                    x = self.new_expr(span, ExprKind::OrBranch { x, is_continue: t.kind == Tok::OrContinue, label });
                }
                Tok::ArrowRight => {
                    self.advance();
                    let name = self.ident()?;
                    let span = self.espan(x).to(name.span);
                    x = self.new_expr(span, ExprKind::ArrowSel { x, name });
                }
                Tok::Period => {
                    self.advance();
                    match self.kind() {
                        Tok::Ident => {
                            let name = self.ident()?;
                            let span = self.espan(x).to(name.span);
                            x = self.new_expr(span, ExprKind::Selector { x, name });
                        }
                        Tok::OpenParen => {
                            self.advance();
                            self.enter_parens();
                            let ty = self.type_expr()?;
                            self.level -= 1;
                            let close = self.expect(Tok::CloseParen, "')'")?;
                            let span = self.espan(x).to(close.span);
                            x = self.new_expr(span, ExprKind::TypeAssert { x, ty });
                        }
                        Tok::Question => {
                            let q = self.advance();
                            let span = self.espan(x).to(q.span);
                            x = self.new_expr(span, ExprKind::MaybeUnwrap(x));
                        }
                        _ => {
                            let t = self.cur();
                            return self.syntax(t.span, format!("Expected a selector, got {}", token_desc(&t, self.src)));
                        }
                    }
                }
                Tok::OpenBracket => {
                    self.advance();
                    self.enter_parens();
                    let lo = if self.kind() == Tok::Colon { None } else { Some(self.expr()?) };
                    if self.kind() == Tok::Colon {
                        self.advance();
                        let hi = if self.kind() == Tok::CloseBracket { None } else { Some(self.expr()?) };
                        self.level -= 1;
                        let close = self.expect(Tok::CloseBracket, "']'")?;
                        let span = self.espan(x).to(close.span);
                        x = self.new_expr(span, ExprKind::Slice { x, lo, hi });
                    } else {
                        if self.kind() == Tok::Comma {
                            self.advance();
                            let col = self.expr()?;
                            self.level -= 1;
                            let close = self.expect(Tok::CloseBracket, "']'")?;
                            let span = self.espan(x).to(close.span);
                            let row = lo.expect("row index");
                            x = self.new_expr(span, ExprKind::MatrixIndex { x, row, col });
                            return Ok(Some(x));
                        }
                        self.level -= 1;
                        let close = self.expect(Tok::CloseBracket, "']'")?;
                        let span = self.espan(x).to(close.span);
                        x = self.new_expr(span, ExprKind::Index { x, i: lo.expect("index") });
                    }
                }
                Tok::Caret => {
                    let t = self.advance();
                    let span = self.espan(x).to(t.span);
                    x = self.new_expr(span, ExprKind::Deref(x));
                }
                Tok::Question => {
                    // `x.?` is handled by Period; a bare '?' here is the ternary operator.
                    return Ok(None);
                }
                _ => return Ok(None),
            }
        }
        Ok(Some(x))
    }

    /// An inline assembly template, `asm(params) -> results [specs] { instructions }`, or an
    /// `asm { ... }` group (upstream `parse_asm_template`). Vili does not implement inline
    /// assembly: the parser skips the balanced brackets and the checker reports the
    /// expression as unsupported, so the contents are not validated.
    fn asm_template(&mut self) -> PResult<ExprId> {
        let start = self.advance().span;
        if self.kind() == Tok::OpenBrace {
            self.skip_balanced()?;
        } else {
            self.skip_balanced()?;
            if self.kind() == Tok::ArrowRight {
                self.advance();
                match self.kind() {
                    Tok::OpenParen => self.skip_balanced()?,
                    Tok::Not => {
                        self.advance();
                    }
                    _ => {
                        self.type_expr()?;
                    }
                }
            }
            self.skip_newline_for_literal();
            if self.kind() == Tok::OpenBracket {
                self.skip_balanced()?;
            }
            self.skip_newline_for_literal();
            if self.kind() != Tok::OpenBrace {
                let t = self.cur();
                return self.syntax(t.span, "Expected a body for an asm template");
            }
            self.skip_balanced()?;
        }
        let span = start.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
        Ok(self.new_expr(span, ExprKind::Asm))
    }

    /// Skips a bracketed token group (at `(`, `[` or `{`), nested groups included.
    fn skip_balanced(&mut self) -> PResult<()> {
        let open = self.cur();
        let mut depth = 0usize;
        loop {
            let t = self.advance();
            match t.kind {
                Tok::OpenParen | Tok::OpenBracket | Tok::OpenBrace => depth += 1,
                Tok::CloseParen | Tok::CloseBracket | Tok::CloseBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(());
                    }
                }
                Tok::Eof => return self.syntax(open.span, "Unclosed bracket"),
                _ => {}
            }
        }
    }

    fn primary(&mut self) -> PResult<ExprId> {
        let t = self.cur();
        let text = self.text(t);
        // `asm` is an upstream keyword (M5.5).
        if t.kind == Tok::Ident && text == "asm" && matches!(self.peek(1).kind, Tok::OpenParen | Tok::OpenBrace) {
            return self.asm_template();
        }
        let kind = match t.kind {
            Tok::Ident => ExprKind::Ident(self.f.names.intern(text)),
            Tok::Int => {
                let v = lexer::parse_int(text).map_err(|e| Diag::new(t.span, Category::Syntax, e))?;
                self.f.ints.push(v);
                ExprKind::Int(IntId(self.f.ints.len() as u32 - 1))
            }
            Tok::Float => {
                if let Some(digits) = text.strip_prefix("0h") {
                    // Upstream `exact_value_float_from_string`: the bit pattern of an f16 (4 hex
                    // digits), f32 (8) or f64 (16), kept exactly, signalling NaNs included
                    // (`floatbits`).
                    let digits: String = digits.chars().filter(|&c| c != '_').collect();
                    let bits = u64::from_str_radix(&digits, 16).ok();
                    let value = match (digits.len(), bits) {
                        (4, Some(b)) => Some(crate::floatbits::f16_to_f64(b as u16)),
                        (8, Some(b)) => Some(crate::floatbits::f32_to_f64(f32::from_bits(b as u32))),
                        (16, Some(b)) => Some(f64::from_bits(b)),
                        _ => None,
                    };
                    match value {
                        Some(v) => ExprKind::HexFloat(self.f.add_lit(&v.to_bits().to_le_bytes())),
                        None => return Err(Diag::new(t.span, Category::Syntax, "Invalid hexadecimal float, expected 4, 8, or 16 digits")),
                    }
                } else {
                    ExprKind::Float(self.f.add_lit(text.as_bytes()))
                }
            }
            Tok::Imag => ExprKind::Imag(self.f.add_lit(text.as_bytes())),
            Tok::Rune => ExprKind::Rune(lexer::decode_rune(text).map_err(|e| Diag::new(t.span, Category::Syntax, e))?),
            Tok::Str => {
                let bytes = lexer::decode_string_at(text).map_err(|(e, off)| {
                    let at = (t.span.lo as usize + off).min(t.span.hi as usize);
                    Diag::new(Span::new(at, at), Category::Syntax, e)
                })?;
                ExprKind::Str(self.f.add_lit(&bytes))
            }
            Tok::OpenParen => {
                self.advance();
                self.enter_parens();
                let inner = self.expr()?;
                self.level -= 1;
                let close = self.expect(Tok::CloseParen, "')'")?;
                let span = t.span.to(close.span);
                return Ok(self.new_expr(span, ExprKind::Paren(inner)));
            }
            Tok::Proc if self.peek(1).kind == Tok::OpenBrace => {
                self.advance();
                self.advance();
                self.enter_parens();
                let mark = self.s_exprs.len();
                while self.kind() != Tok::CloseBrace {
                    let mut e = self.expr()?;
                    if self.kind() == Tok::Where {
                        self.advance();
                        let cond = self.expr()?;
                        let span = self.espan(e).to(self.espan(cond));
                        e = self.new_expr(span, ExprKind::GroupWhere { x: e, cond });
                    }
                    self.s_exprs.push(e);
                    if self.kind() == Tok::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.level -= 1;
                let close = self.expect(Tok::CloseBrace, "'}'")?;
                let procs = self.close_exprs(mark);
                return Ok(self.new_expr(t.span.to(close.span), ExprKind::ProcGroup(procs)));
            }
            Tok::Proc => {
                let saved = self.no_compound.take();
                let lit = self.proc_lit();
                self.no_compound = saved;
                let lit = lit?;
                return Ok(self.proc_expr(lit));
            }
            Tok::Context => ExprKind::Context,
            Tok::Hash => return self.hash_operand(),
            Tok::Period => {
                self.advance();
                let name = self.ident()?;
                return Ok(self.new_expr(t.span.to(name.span), ExprKind::ImplicitSel(name)));
            }
            // Upstream `parse_operand`: `{` in operand position is always a compound literal.
            Tok::OpenBrace => return self.compound(None, t.span),
            Tok::OpenBracket | Tok::Struct | Tok::Enum | Tok::Union | Tok::BitSet | Tok::Distinct => {
                return self.type_operand();
            }
            Tok::Map | Tok::BitField | Tok::Matrix | Tok::Typeid | Tok::Dollar => {
                return self.type_operand();
            }
            Tok::Uninit => {
                self.advance();
                return Ok(self.new_expr(t.span, ExprKind::Uninit));
            }
            _ => return self.syntax(t.span, format!("Expected an operand, got {}", token_desc(&t, self.src))),
        };
        self.advance();
        Ok(self.new_expr(t.span, kind))
    }
}

/// The value of an IEEE binary16 bit pattern (exact in f64).
pub fn f16_bits_to_f64(b: u16) -> f64 {
    crate::floatbits::f16_to_f64(b)
}

/// Upstream's message for `#bounds_check`/`#no_bounds_check` before anything but the
/// statements it applies to (M6.5).
fn check_directive_msg(d: &str) -> String {
    format!("#{d} may only be applied to the following statements: '{{}}', 'if', 'when', 'for', 'switch', 'return', 'defer', assignment, variable declaration")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_input_is_an_error_not_a_panic() {
        // Found by `difftest fuzz`: the semicolon inserted at end of file had a span one
        // byte past the source.
        for src in ["package main\nmain :: proc() {\n\ty := !", "package main\nx := -", "package main\nx :: (1 +"] {
            assert!(parse_file(src).is_err(), "{src:?}");
        }
        // Deep nesting stops at upstream's 100-level limit, a syntax error at the 100th `(`
        // (M5.5 hardening; before, Vili's own deeper limit was `[unsupported]`). Run on the
        // driver's large stack (see main.rs), not a test thread's.
        let deep = format!("package main\nx :: {}1{}\n", "(".repeat(5000), ")".repeat(5000));
        let e = std::thread::Builder::new().stack_size(crate::FRONTEND_STACK).spawn(move || parse_file(&deep).unwrap_err()).unwrap().join().unwrap();
        assert_eq!(e.cat, Category::Syntax);
        assert!(e.msg.contains("nested too deeply"), "{}", e.msg);
        assert_eq!(e.span.lo, "package main\nx :: ".len() as u32 + 99); // 2:105, as the official compiler
    }

    #[test]
    fn parses_basic_program() {
        let src = "package main\n\nfoo :: proc(a, b: i32) -> i32 {\n\tif a > b {\n\t\treturn a\n\t}\n\telse {\n\t\treturn b\n\t}\n}\nmain :: proc() {\n\tx := foo(1, 2) * 3 + 4\n\tfor i in 0..<10 { x += i }\n}\n";
        let f = parse_file(src).unwrap();
        assert_eq!(f.decls.len(), 2);
    }

    #[test]
    fn precedence() {
        let f = parse_file("package main\nX :: 1 + 2 * 3 << 1\n").unwrap();
        let Decl::Const { value, .. } = &f.decls[0] else { panic!() };
        let ExprKind::Binary { op, .. } = f.expr(*value).kind else { panic!() };
        assert_eq!(op, BinaryOp::Add);
    }

    #[test]
    fn unsupported_is_not_syntax() {
        // Valid Odin outside Vili's support (the official compiler accepts it).
        // M5: this test used `0h1`, which is not valid Odin: official dev-2026-12 reports
        // "Syntax Error: Invalid hexadecimal float, expected 4, 8, or 16 digits, got 1",
        // and Vili now does too (`hex_float_digit_count_is_syntax`). M5.5: `A, B :: 1, 2`,
        // used next, is now supported; a by-reference interval loop is not.
        let e = parse_file("package main\nmain :: proc() { for &i in 0..<3 {} }\n").unwrap_err();
        assert_eq!(e.cat, Category::Unsupported);
    }

    #[test]
    fn hex_float_digit_count_is_syntax() {
        // As official dev-2026-12: a hexadecimal float needs 4, 8 or 16 digits.
        let e = parse_file("package main\nmain :: proc() { x := 0h1 }\n").unwrap_err();
        assert_eq!(e.cat, Category::Syntax);
    }

    #[test]
    fn m3b_syntax() {
        let src = "package main
P :: struct #packed { a, b: u8, c: ^P }
E :: enum u8 { A, B = 4 }
U :: union #no_nil { int, f64 }
B :: bit_set[E; u16]
R :: bit_set[0..<8]
D :: distinct [4]int
G :: proc{f, g}
f :: proc(p: ^P, s: []int) -> (x: int, ok: bool) {
    defer p.a = 1
    a := [3]int{1, 2, 3}
    q := P{a = 1, b = 2}
    if .A in (B{.A}) { x = a[1] + s[0:2][1] }
    for v, i in a { x += v * i }
    switch v in U(1) { case int: x += v; case f64: }
    p^.c = &q
    return x, true
}
";
        let f = parse_file(src).unwrap();
        assert_eq!(f.type_lits.len(), 5);
        let Decl::Proc { lit, .. } = &f.decls[7] else { panic!() };
        assert_eq!(lit.results.len(), 2);
        // A `{` after an operand in a control header starts the body.
        let f = parse_file("package main\nmain :: proc() { x := 1; if x == x { } }\n").unwrap();
        assert_eq!(f.decls.len(), 1);
    }
}
