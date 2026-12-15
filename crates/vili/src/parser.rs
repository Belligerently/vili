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
    let toks = lexer::tokenize(src)?;
    // Arena capacities from the token count (measured on the synthetic workloads: about
    // 0.45 expressions and 0.1 statements per token), so the arenas rarely reallocate.
    let n = toks.len();
    let f = File { exprs: Vec::with_capacity(n / 2), stmts: Vec::with_capacity(n / 8), expr_lists: Vec::with_capacity(n / 16), ..File::default() };
    let mut p = Parser {
        src,
        toks,
        p: 0,
        level: 0,
        depth: 0,
        heights: Vec::with_capacity(n / 2),
        f,
        s_exprs: Vec::new(),
        s_stmts: Vec::new(),
        s_names: Vec::new(),
        s_clauses: Vec::new(),
        s_items: Vec::new(),
        no_compound: None,
    };
    p.f.file_starts = file_starts.to_vec();
    p.file()?;
    Ok(p.f)
}

struct Parser<'s> {
    src: &'s str,
    toks: Vec<Token>,
    p: usize,
    /// The file being built (arenas, list buffers, interner).
    f: File,
    /// Scratch stacks for lists under construction: a list's items are pushed above a mark
    /// and moved into the file's shared buffer when the list is complete (nested lists are
    /// completed first, so they never interleave).
    s_exprs: Vec<ExprId>,
    s_stmts: Vec<StmtId>,
    s_names: Vec<Name>,
    s_clauses: Vec<CaseClause>,
    s_items: Vec<CaseItem>,
    /// Parenthesis depth (upstream `expr_level`): inside `(...)` newlines are ignored.
    level: i32,
    /// Recursion depth of `stmt`/`unary`, bounded so hostile input cannot exhaust the stack.
    depth: u32,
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
        Err(Diag::new(span, Category::Unsupported, format!("{what} is not supported by Vili (M1 subset)")))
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
    fn too_deep<T>(&self, span: Span) -> PResult<T> {
        Err(Diag::new(
            span,
            Category::Unsupported,
            format!("nesting deeper than {MAX_NESTING} levels (or expressions taller than {MAX_EXPR_HEIGHT}) is not supported by Vili (M1 subset)"),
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
            if matches!(next.kind, Tok::OpenBrace | Tok::Else) {
                let between = &self.src[t.span.hi as usize..next.span.lo as usize];
                if !between.contains('\n') {
                    self.advance();
                }
            }
        }
    }

    fn file(&mut self) -> PResult<()> {
        while self.kind() == Tok::Semicolon {
            self.advance();
        }
        if self.kind() == Tok::Hash {
            return self.unsupported(self.cur().span, "file tags (#+...)");
        }
        self.expect(Tok::Package, "'package'")?;
        self.f.package = self.ident()?;
        self.expect_semi()?;
        let mut decls = Vec::new();
        let mut next_file = 1;
        loop {
            if next_file < self.f.file_starts.len() && (self.kind() == Tok::Eof || self.cur().span.lo >= self.f.file_starts[next_file]) {
                // The next file of the package: its own package clause.
                while self.kind() == Tok::Semicolon {
                    self.advance();
                }
                if self.kind() == Tok::Hash {
                    return self.unsupported(self.cur().span, "file tags (#+...)");
                }
                self.expect(Tok::Package, "'package'")?;
                let name = self.ident()?;
                if self.f.name(&name) != self.f.name(&self.f.package) {
                    let (a, b) = (self.f.name(&name).to_string(), self.f.name(&self.f.package).to_string());
                    return self.syntax(name.span, format!("Different package name '{a}', expected '{b}'"));
                }
                self.expect_semi()?;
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
                    decls.push(d);
                    self.expect_semi()?;
                }
            }
        }
        self.f.decls = decls;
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

    fn top_decl(&mut self) -> PResult<Decl> {
        let t = self.cur();
        match t.kind {
            Tok::At => {
                let attrs = self.attributes()?;
                let d = self.top_decl()?;
                match d {
                    Decl::Proc { name, attrs: mut inner, lit } => {
                        let mut all = attrs;
                        all.append(&mut inner);
                        Ok(Decl::Proc { name, attrs: all, lit })
                    }
                    _ => self.unsupported(t.span, "attributes on non-procedure declarations"),
                }
            }
            Tok::Import => self.unsupported(t.span, "import declarations"),
            Tok::When => self.unsupported(t.span, "'when' statements"),
            Tok::Hash => self.unsupported(t.span, "directives"),
            Tok::Using => self.unsupported(t.span, "'using'"),
            Tok::Foreign => {
                self.advance();
                if self.kind() == Tok::Import {
                    self.advance();
                    if self.kind() == Tok::OpenBrace {
                        return self.unsupported(self.cur().span, "grouped foreign imports");
                    }
                    let name = self.ident()?;
                    let pt = self.expect(Tok::Str, "a library path string")?;
                    let path = lexer::decode_string(self.text(pt)).map_err(|e| Diag::new(pt.span, Category::Syntax, e))?;
                    Ok(Decl::ForeignImport { name, path: String::from_utf8_lossy(&path).into_owned(), path_span: pt.span })
                } else {
                    let lib = self.ident()?;
                    self.skip_newline_for_literal();
                    self.expect(Tok::OpenBrace, "'{'")?;
                    let mut procs = Vec::new();
                    loop {
                        match self.kind() {
                            Tok::CloseBrace => {
                                self.advance();
                                break;
                            }
                            Tok::Semicolon => {
                                self.advance();
                            }
                            Tok::At => return self.unsupported(self.cur().span, "attributes inside foreign blocks"),
                            Tok::Ident => {
                                let name = self.ident()?;
                                self.expect(Tok::Colon, "'::'")?;
                                if self.kind() != Tok::Colon {
                                    return self.unsupported(self.cur().span, "foreign variables");
                                }
                                self.advance();
                                if self.kind() != Tok::Proc {
                                    return self.unsupported(self.cur().span, "non-procedure foreign declarations");
                                }
                                let lit = self.proc_lit()?;
                                if lit.body.is_some() {
                                    return self.syntax(lit.span, "Procedures in a foreign block must use '---'");
                                }
                                procs.push((name, lit));
                                self.expect_semi()?;
                            }
                            _ => {
                                let t = self.cur();
                                return self.syntax(t.span, format!("Expected a foreign procedure declaration, got {}", token_desc(&t, self.src)));
                            }
                        }
                    }
                    Ok(Decl::ForeignBlock { lib, procs })
                }
            }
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
                        return self.unsupported(names[1].span, "multiple constant declarations");
                    }
                    return self.const_value(names.pop().unwrap(), None);
                }
                let ty = if self.kind() == Tok::Eq { None } else { Some(self.type_expr()?) };
                match self.kind() {
                    Tok::Colon => {
                        self.advance();
                        if names.len() != 1 {
                            return self.unsupported(names[1].span, "multiple constant declarations");
                        }
                        self.const_value(names.pop().unwrap(), ty)
                    }
                    Tok::Eq => {
                        self.advance();
                        let values = self.expr_list()?;
                        let names = self.f.push_list(names);
                        Ok(Decl::Var { names, ty, values, span: colon.span })
                    }
                    _ => {
                        let names = self.f.push_list(names);
                        Ok(Decl::Var { names, ty, values: ExprList::EMPTY, span: colon.span })
                    }
                }
            }
            _ => self.syntax(t.span, format!("Expected a declaration, got {}", token_desc(&t, self.src))),
        }
    }

    fn const_value(&mut self, name: Name, ty: Option<ExprId>) -> PResult<Decl> {
        match self.kind() {
            Tok::Proc if self.peek(1).kind == Tok::OpenBrace => {
                let start = self.advance().span;
                self.advance();
                self.enter_parens();
                let mark = self.s_exprs.len();
                while self.kind() != Tok::CloseBrace {
                    let n = self.ident()?;
                    let e = self.new_expr(n.span, ExprKind::Ident(n.sym));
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
                let value = self.new_expr(start.to(close.span), ExprKind::ProcGroup(procs));
                Ok(Decl::Const { name, ty, value })
            }
            Tok::Proc => {
                if let Some(t) = ty {
                    return self.unsupported(self.espan(t), "typed procedure constants");
                }
                let lit = self.proc_lit()?;
                if lit.body.is_none() {
                    return self.unsupported(lit.span, "procedure declarations without a body outside foreign blocks");
                }
                Ok(Decl::Proc { name, attrs: Vec::new(), lit })
            }
            Tok::BitField | Tok::Map | Tok::Matrix => self.unsupported(self.cur().span, &format!("'{}' types", self.text(self.cur()))),
            Tok::Hash => self.unsupported(self.cur().span, "directives"),
            _ => {
                let value = self.expr()?;
                Ok(Decl::Const { name, ty, value })
            }
        }
    }

    fn proc_lit(&mut self) -> PResult<ProcLit> {
        let start = self.expect(Tok::Proc, "'proc'")?.span;
        let cc = if self.kind() == Tok::Str {
            let t = self.advance();
            let s = lexer::decode_string(self.text(t)).map_err(|e| Diag::new(t.span, Category::Syntax, e))?;
            Some((String::from_utf8_lossy(&s).into_owned(), t.span))
        } else {
            None
        };
        if self.kind() == Tok::OpenBrace {
            return self.unsupported(self.cur().span, "procedure groups");
        }
        self.expect(Tok::OpenParen, "'('")?;
        let mut params = Vec::new();
        let mut seen_vararg = false;
        while self.kind() != Tok::CloseParen {
            let mut c_vararg = false;
            if self.kind() == Tok::Hash {
                let h = self.advance();
                let d = self.ident()?;
                let dname = self.f.name(&d);
                if dname != "c_vararg" {
                    return self.unsupported(h.span.to(d.span), &format!("parameter directive #{dname}"));
                }
                c_vararg = true;
            }
            match self.kind() {
                Tok::Using => return self.unsupported(self.cur().span, "'using' parameters"),
                Tok::Dollar => return self.unsupported(self.cur().span, "polymorphic parameters"),
                _ => {}
            }
            let mut group = vec![self.ident()?];
            while self.kind() == Tok::Comma {
                self.advance();
                if self.kind() == Tok::Hash {
                    return self.unsupported(self.cur().span, "directives inside a parameter group");
                }
                group.push(self.ident()?);
            }
            if self.kind() != Tok::Colon {
                return self.unsupported(self.cur().span, "unnamed parameters");
            }
            self.advance();
            if self.kind() == Tok::Eq {
                return self.unsupported(self.cur().span, "parameters with default values");
            }
            let variadic = if self.kind() == Tok::Ellipsis {
                self.advance();
                true
            } else {
                false
            };
            let ty = self.type_expr_or_any(variadic)?;
            if self.kind() == Tok::Eq {
                return self.unsupported(self.cur().span, "parameters with default values");
            }
            if variadic && !c_vararg {
                return self.unsupported(self.espan(ty), "Odin variadic parameters (only #c_vararg ..any)");
            }
            if c_vararg && !variadic {
                return self.syntax(self.espan(ty), "#c_vararg requires a variadic '..' parameter");
            }
            if seen_vararg {
                return self.syntax(group[0].span, "Variadic parameter must be the last parameter");
            }
            seen_vararg |= c_vararg;
            for name in group {
                params.push(Param { name, ty, c_vararg });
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
        self.expect(Tok::CloseParen, "')'")?;
        let mut results = Vec::new();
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
                            if self.kind() == Tok::Eq {
                                return self.unsupported(self.cur().span, "results with default values");
                            }
                            let ty = self.type_expr()?;
                            if self.kind() == Tok::Eq {
                                return self.unsupported(self.cur().span, "results with default values");
                            }
                            for n in group {
                                results.push((Some(n), ty));
                            }
                        } else {
                            let ty = self.type_expr()?;
                            results.push((None, ty));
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
                _ => results.push((None, self.type_expr()?)),
            }
        }
        if self.kind() == Tok::Where {
            return self.unsupported(self.cur().span, "'where' clauses");
        }
        if self.kind() == Tok::Hash {
            return self.unsupported(self.cur().span, "procedure tags");
        }
        if self.kind() == Tok::Uninit {
            let t = self.advance();
            return Ok(ProcLit { span: start.to(t.span), cc, params, results, diverging, body: None });
        }
        self.skip_newline_for_literal();
        if self.kind() != Tok::OpenBrace {
            let t = self.cur();
            return self.syntax(t.span, format!("Expected '{{' or '---', got {}", token_desc(&t, self.src)));
        }
        let body = self.block()?;
        Ok(ProcLit { span: start.to(body.span), cc, params, results, diverging, body: Some(body) })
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

    fn type_expr_or_any(&mut self, variadic: bool) -> PResult<ExprId> {
        if variadic && self.kind() == Tok::Ident && self.text(self.cur()) == "any" {
            let t = self.advance();
            let sym = self.f.names.intern("any");
            return Ok(self.new_expr(t.span, ExprKind::Ident(sym)));
        }
        self.type_expr()
    }

    fn type_expr(&mut self) -> PResult<ExprId> {
        let t = self.cur();
        match t.kind {
            Tok::Ident => {
                self.advance();
                if self.kind() == Tok::Period {
                    return self.unsupported(t.span.to(self.cur().span), "package-qualified types");
                }
                let sym = self.f.names.intern(self.text(t));
                Ok(self.new_expr(t.span, ExprKind::Ident(sym)))
            }
            Tok::OpenParen => {
                self.advance();
                let inner = self.type_expr()?;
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
            Tok::Struct | Tok::Enum | Tok::Union | Tok::BitSet => self.type_lit(),
            Tok::BitField | Tok::Map | Tok::Matrix => self.unsupported(t.span, &format!("'{}' types", self.text(t))),
            Tok::Proc => self.unsupported(t.span, "procedure types"),
            Tok::Typeid => self.unsupported(t.span, "typeid"),
            Tok::Dollar => self.unsupported(t.span, "polymorphic types"),
            Tok::Hash => self.unsupported(t.span, "type directives"),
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
            Tok::Dynamic => return self.unsupported(self.cur().span, "dynamic arrays"),
            _ => {
                self.enter_parens();
                let len = self.expr()?;
                self.level -= 1;
                self.expect(Tok::CloseBracket, "']'")?;
                ExprKind::ArrayType { len: Some(len), elem: self.type_expr()? }
            }
        };
        let elem = match kind {
            ExprKind::SliceType(e) | ExprKind::MultiPointerType(e) | ExprKind::ArrayType { elem: e, .. } => e,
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

    fn type_lit(&mut self) -> PResult<ExprId> {
        let t = self.advance();
        let lit = match t.kind {
            Tok::Struct => {
                let (mut packed, mut raw_union, mut align) = (false, false, None);
                for (n, arg) in self.record_directives()? {
                    match (self.f.name(&n), arg) {
                        ("packed", None) => packed = true,
                        ("raw_union", None) => raw_union = true,
                        ("align", Some(a)) => align = Some(a),
                        (d, _) => return self.unsupported(n.span, &format!("struct directive #{d}")),
                    }
                }
                if self.kind() == Tok::Where {
                    return self.unsupported(self.cur().span, "'where' clauses");
                }
                if self.kind() == Tok::OpenParen {
                    return self.unsupported(self.cur().span, "polymorphic structs");
                }
                self.skip_newline_for_literal();
                self.expect(Tok::OpenBrace, "'{'")?;
                self.enter_parens();
                let mut fields = Vec::new();
                while self.kind() != Tok::CloseBrace {
                    if self.kind() == Tok::Using {
                        return self.unsupported(self.cur().span, "'using' fields");
                    }
                    let mut group = vec![self.ident()?];
                    while self.kind() == Tok::Comma {
                        self.advance();
                        group.push(self.ident()?);
                    }
                    self.expect(Tok::Colon, "':'")?;
                    let ty = self.type_expr()?;
                    if self.kind() == Tok::Str {
                        return self.unsupported(self.cur().span, "struct field tags");
                    }
                    fields.push((group, ty));
                    if self.kind() == Tok::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.level -= 1;
                self.expect(Tok::CloseBrace, "'}'")?;
                TypeLit::Struct { fields, packed, raw_union, align }
            }
            Tok::Union => {
                let (mut no_nil, mut shared_nil, mut align) = (false, false, None);
                for (n, arg) in self.record_directives()? {
                    match (self.f.name(&n), arg) {
                        ("no_nil", None) => no_nil = true,
                        ("shared_nil", None) => shared_nil = true,
                        ("align", Some(a)) => align = Some(a),
                        (d, _) => return self.unsupported(n.span, &format!("union directive #{d}")),
                    }
                }
                if self.kind() == Tok::OpenParen {
                    return self.unsupported(self.cur().span, "polymorphic unions");
                }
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
                TypeLit::Union { variants, no_nil, shared_nil, align }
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
        let close = self.advance();
        let stmts = self.close_stmts(mark);
        Ok(Block { stmts, span: open.span.to(close.span) })
    }

    /// Body of `if`/`for`/`switch`: a block, or `do stmt` on the same line.
    fn body(&mut self) -> PResult<Block> {
        if self.kind() == Tok::Do {
            return self.unsupported(self.cur().span, "'do' bodies");
        }
        self.skip_newline_for_literal();
        self.block()
    }

    fn stmt(&mut self) -> PResult<StmtId> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return self.too_deep(self.cur().span);
        }
        let r = self.stmt_inner();
        self.depth -= 1;
        r
    }

    fn stmt_inner(&mut self) -> PResult<StmtId> {
        let t = self.cur();
        match t.kind {
            Tok::OpenBrace => {
                let b = self.block()?;
                Ok(self.new_stmt(b.span, StmtKind::Block(b)))
            }
            Tok::If => self.if_stmt(),
            Tok::For => self.for_stmt(None),
            Tok::Switch => self.switch_stmt(None),
            Tok::Return => {
                self.advance();
                let values = if matches!(self.kind(), Tok::Semicolon | Tok::CloseBrace | Tok::Eof) { ExprList::EMPTY } else { self.expr_list()? };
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
            Tok::When => self.unsupported(t.span, "'when' statements"),
            Tok::Using => self.unsupported(t.span, "'using'"),
            Tok::Hash => self.unsupported(t.span, "statement directives"),
            Tok::At => self.unsupported(t.span, "attributes on local declarations"),
            Tok::Foreign => self.unsupported(t.span, "local foreign blocks"),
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
            Tok::CmpAndEq | Tok::CmpOrEq => return self.unsupported(t.span, "'&&=' and '||='"),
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
                    if is_const && self.kind() == Tok::Proc {
                        return self.unsupported(self.cur().span, "nested procedures");
                    }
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
                let r = self.if_stmt();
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
            let body = self.block()?;
            let span = fin(self);
            return Ok(self.new_stmt(span, StmtKind::For { label, init: None, cond: None, post: None, body }));
        }
        // Range loop: `for x in a..<b`, `for in a..<b`.
        let is_range = self.kind() == Tok::In
            || (self.kind() == Tok::Ident && self.peek(1).kind == Tok::In)
            || (self.kind() == Tok::Ident && self.peek(1).kind == Tok::Comma);
        let is_range = is_range || (self.kind() == Tok::And && self.peek(1).kind == Tok::Ident && matches!(self.peek(2).kind, Tok::In | Tok::Comma));
        if is_range {
            let by_ref = if self.kind() == Tok::And {
                self.advance();
                true
            } else {
                false
            };
            let var = if self.kind() == Tok::Ident { Some(self.ident()?) } else { None };
            let second = if self.kind() == Tok::Comma {
                self.advance();
                Some(self.ident()?)
            } else {
                None
            };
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
                let vals = self.f.push_list(names);
                self.no_compound = None;
                let body = self.body()?;
                let span = fin(self);
                return Ok(self.new_stmt(span, StmtKind::ForIn { label, vals, by_ref, x: lo, body }));
            }
            if second.is_some() || by_ref {
                return self.unsupported(kw.span, "two-variable or by-reference interval loops");
            }
            let (lo, hi, inclusive) = self.range_after(lo)?;
            self.no_compound = None;
            let body = self.body()?;
            let span = fin(self);
            return Ok(self.new_stmt(span, StmtKind::ForRange { label, var, lo, hi, inclusive, body }));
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
        let cond = if self.kind() == Tok::Semicolon { None } else { Some(self.expr()?) };
        self.expect(Tok::Semicolon, "';'")?;
        let post = if self.kind() == Tok::OpenBrace { None } else { Some(self.simple_stmt()?) };
        self.no_compound = None;
        let body = self.body()?;
        let span = fin(self);
        Ok(self.new_stmt(span, StmtKind::For { label, init, cond, post, body }))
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
        loop {
            match self.kind() {
                Tok::CloseBrace => {
                    self.advance();
                    break;
                }
                Tok::Semicolon => {
                    self.advance();
                }
                Tok::Case => {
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

    fn binary(&mut self, prec_in: i32) -> PResult<ExprId> {
        let mut x = self.unary()?;
        loop {
            let t = self.cur();
            let prec = self.precedence(t.kind);
            if prec == 0 || prec < prec_in {
                return Ok(x);
            }
            match t.kind {
                Tok::Question => {
                    self.advance();
                    let a = self.expr()?;
                    self.expect(Tok::Colon, "':' in ternary expression")?;
                    let b = self.expr()?;
                    let span = self.espan(x).to(self.espan(b));
                    x = self.new_expr(span, ExprKind::Ternary { cond: x, then_: a, else_: b });
                    continue;
                }
                Tok::If => {
                    self.advance();
                    let cond = self.expr()?;
                    self.expect(Tok::Else, "'else' in ternary expression")?;
                    let b = self.expr()?;
                    let span = self.espan(x).to(self.espan(b));
                    x = self.new_expr(span, ExprKind::Ternary { cond, then_: x, else_: b });
                    continue;
                }
                Tok::When => return self.unsupported(t.span, "'when' ternary expressions"),
                Tok::OrElse => return self.unsupported(t.span, "'or_else'"),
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
            x = self.new_expr(span, ExprKind::Binary { op, op_span: t.span, l: x, r: y });
        }
    }

    fn unary(&mut self) -> PResult<ExprId> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return self.too_deep(self.cur().span);
        }
        let r = self.unary_inner();
        self.depth -= 1;
        r
    }

    fn unary_inner(&mut self) -> PResult<ExprId> {
        let t = self.cur();
        let op = match t.kind {
            Tok::Add => Some(UnaryOp::Pos),
            Tok::Sub => Some(UnaryOp::Neg),
            Tok::Not => Some(UnaryOp::Not),
            Tok::Xor => Some(UnaryOp::BitNot),
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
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
                let ty = self.type_expr()?;
                return self.postfix(ty);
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
            Tok::AutoCast => return self.unsupported(t.span, "'auto_cast'"),
            _ => {}
        }
        let x = self.primary()?;
        self.postfix(x)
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
        while self.kind() != Tok::CloseBrace {
            let e = self.expr()?;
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
        self.no_compound = saved;
        self.level -= 1;
        let close = self.expect(Tok::CloseBrace, "'}'")?;
        let elems = self.close_exprs(mark);
        Ok(self.new_expr(start.to(close.span), ExprKind::Compound { ty, elems }))
    }

    fn postfix(&mut self, mut x: ExprId) -> PResult<ExprId> {
        loop {
            match self.kind() {
                Tok::OpenBrace
                    if self.compound_allowed()
                        && matches!(self.f.expr(x).kind, ExprKind::Ident(_) | ExprKind::ArrayType { .. } | ExprKind::SliceType(_) | ExprKind::TypeLit(_)) =>
                {
                    let span = self.espan(x);
                    x = self.compound(Some(x), span)?;
                }
                Tok::OpenParen => {
                    self.advance();
                    self.enter_parens();
                    let mark = self.s_exprs.len();
                    loop {
                        if self.kind() == Tok::CloseParen {
                            break;
                        }
                        if self.kind() == Tok::Ellipsis {
                            return self.unsupported(self.cur().span, "spread arguments");
                        }
                        let a = self.expr()?;
                        if self.kind() == Tok::Eq {
                            return self.unsupported(self.espan(a), "named arguments");
                        }
                        self.s_exprs.push(a);
                        if self.kind() == Tok::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.level -= 1;
                    let close = self.expect(Tok::CloseParen, "')'")?;
                    let args = self.close_exprs(mark);
                    let span = self.espan(x).to(close.span);
                    x = self.new_expr(span, ExprKind::Call { callee: x, args });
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
                        Tok::Question => return self.unsupported(self.cur().span, "'.?' type assertions"),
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
                            return self.unsupported(self.cur().span, "matrix indexing");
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
                    return Ok(x);
                }
                _ => return Ok(x),
            }
        }
    }

    fn primary(&mut self) -> PResult<ExprId> {
        let t = self.cur();
        let text = self.text(t);
        let kind = match t.kind {
            Tok::Ident => ExprKind::Ident(self.f.names.intern(text)),
            Tok::Int => {
                let v = lexer::parse_int(text).map_err(|e| Diag::new(t.span, Category::Syntax, e))?;
                self.f.ints.push(v);
                ExprKind::Int(IntId(self.f.ints.len() as u32 - 1))
            }
            Tok::Float => {
                if let Some(digits) = text.strip_prefix("0h") {
                    // Upstream `exact_value_float_from_string`: the bit pattern of an f32 (8 hex
                    // digits) or f64 (16 digits), kept as an f64 constant. f16 patterns (4 digits)
                    // and signalling NaNs (which a float conversion would quieten) are outside
                    // the M1 subset.
                    let digits: String = digits.chars().filter(|&c| c != '_').collect();
                    let bits = u64::from_str_radix(&digits, 16).ok();
                    let value = match (digits.len(), bits) {
                        (8, Some(b)) => Some(f32::from_bits(b as u32)).filter(|f| !f.is_nan() || b & 0x0040_0000 != 0).map(f64::from),
                        (16, Some(b)) => Some(f64::from_bits(b)).filter(|f| !f.is_nan() || b & 0x0008_0000_0000_0000 != 0),
                        _ => None,
                    };
                    match value {
                        Some(v) => ExprKind::HexFloat(self.f.add_lit(&v.to_bits().to_le_bytes())),
                        None => return self.unsupported(t.span, "hexadecimal float literals other than f32/f64 bit patterns of quiet values"),
                    }
                } else {
                    ExprKind::Float(self.f.add_lit(text.as_bytes()))
                }
            }
            Tok::Imag => return self.unsupported(t.span, "imaginary literals"),
            Tok::Rune => ExprKind::Rune(lexer::decode_rune(text).map_err(|e| Diag::new(t.span, Category::Syntax, e))?),
            Tok::Str => {
                let bytes = lexer::decode_string(text).map_err(|e| Diag::new(t.span, Category::Syntax, e))?;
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
            Tok::Proc => return self.unsupported(t.span, "procedure literals as values"),
            Tok::Context => return self.unsupported(t.span, "'context'"),
            Tok::Hash => return self.unsupported(t.span, "directives"),
            Tok::Period => {
                self.advance();
                let name = self.ident()?;
                return Ok(self.new_expr(t.span.to(name.span), ExprKind::ImplicitSel(name)));
            }
            Tok::OpenBrace if self.compound_allowed() => return self.compound(None, t.span),
            Tok::OpenBracket | Tok::Struct | Tok::Enum | Tok::Union | Tok::BitSet | Tok::Distinct => {
                return self.type_expr();
            }
            Tok::Map | Tok::BitField | Tok::Matrix | Tok::Typeid | Tok::Dollar => {
                return self.unsupported(t.span, &format!("'{}'", self.text(t)));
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
        // The nesting limit assumes the driver's large stack (see main.rs), not a test thread's.
        let deep = format!("package main\nx :: {}1{}\n", "(".repeat(5000), ")".repeat(5000));
        let cat = std::thread::Builder::new().stack_size(crate::FRONTEND_STACK).spawn(move || parse_file(&deep).unwrap_err().cat).unwrap().join().unwrap();
        assert_eq!(cat, Category::Unsupported);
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
        let e = parse_file("package main\nmain :: proc() { when true {} }\n").unwrap_err();
        assert_eq!(e.cat, Category::Unsupported);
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
