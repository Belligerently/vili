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
    let toks = lexer::tokenize(src)?;
    let mut p = Parser { src, toks, p: 0, next_id: 0, level: 0, depth: 0, heights: Vec::new() };
    p.file()
}

struct Parser<'s> {
    src: &'s str,
    toks: Vec<Token>,
    p: usize,
    next_id: u32,
    /// Parenthesis depth (upstream `expr_level`): inside `(...)` newlines are ignored.
    level: i32,
    /// Recursion depth of `stmt`/`unary`, bounded so hostile input cannot exhaust the stack.
    depth: u32,
    /// Height of every expression tree built so far, indexed by `ExprId`.
    heights: Vec<u32>,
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
    fn new_expr(&mut self, span: Span, kind: ExprKind) -> Expr {
        let id = self.next_id;
        self.next_id += 1;
        let h = |e: &Expr| self.heights[e.id as usize];
        let child = match &kind {
            ExprKind::Paren(x) | ExprKind::Unary { x, .. } => h(x),
            ExprKind::Cast { ty, x } => h(ty).max(h(x)),
            ExprKind::Binary { l, r, .. } => h(l).max(h(r)),
            ExprKind::Ternary { cond, then_, else_ } => h(cond).max(h(then_)).max(h(else_)),
            ExprKind::Call { callee, args } => args.iter().map(h).max().unwrap_or(0).max(h(callee)),
            _ => 0,
        };
        self.heights.push(child + 1);
        Expr { id, span, kind }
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
        Ok(Name { name: self.text(t).to_string(), span: t.span })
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

    fn file(&mut self) -> PResult<File> {
        while self.kind() == Tok::Semicolon {
            self.advance();
        }
        if self.kind() == Tok::Hash {
            return self.unsupported(self.cur().span, "file tags (#+...)");
        }
        self.expect(Tok::Package, "'package'")?;
        let package = self.ident()?;
        self.expect_semi()?;
        let mut decls = Vec::new();
        loop {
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
        Ok(File { package, decls, expr_count: self.next_id })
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
                        Ok(Decl::Var { names, ty, values, span: colon.span })
                    }
                    _ => Ok(Decl::Var { names, ty, values: Vec::new(), span: colon.span }),
                }
            }
            _ => self.syntax(t.span, format!("Expected a declaration, got {}", token_desc(&t, self.src))),
        }
    }

    fn const_value(&mut self, name: Name, ty: Option<Expr>) -> PResult<Decl> {
        match self.kind() {
            Tok::Proc => {
                if let Some(t) = ty {
                    return self.unsupported(t.span, "typed procedure constants");
                }
                let lit = self.proc_lit()?;
                if lit.body.is_none() {
                    return self.unsupported(lit.span, "procedure declarations without a body outside foreign blocks");
                }
                Ok(Decl::Proc { name, attrs: Vec::new(), lit })
            }
            Tok::Struct | Tok::Enum | Tok::Union | Tok::BitSet | Tok::BitField | Tok::Distinct | Tok::Map | Tok::Matrix => {
                self.unsupported(self.cur().span, "user-defined types other than aliases")
            }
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
                if d.name != "c_vararg" {
                    return self.unsupported(h.span.to(d.span), &format!("parameter directive #{}", d.name));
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
                return self.unsupported(ty.span, "Odin variadic parameters (only #c_vararg ..any)");
            }
            if c_vararg && !variadic {
                return self.syntax(ty.span, "#c_vararg requires a variadic '..' parameter");
            }
            if seen_vararg {
                return self.syntax(group[0].span, "Variadic parameter must be the last parameter");
            }
            seen_vararg |= c_vararg;
            for name in group {
                params.push(Param { name, ty: ty.clone(), c_vararg });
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
        let mut result = None;
        let mut diverging = false;
        if self.kind() == Tok::ArrowRight {
            self.advance();
            match self.kind() {
                Tok::Not => {
                    self.advance();
                    diverging = true;
                }
                Tok::OpenParen => return self.unsupported(self.cur().span, "multiple or named results"),
                _ => result = Some(self.type_expr()?),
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
            return Ok(ProcLit { span: start.to(t.span), cc, params, result, diverging, body: None });
        }
        self.skip_newline_for_literal();
        if self.kind() != Tok::OpenBrace {
            let t = self.cur();
            return self.syntax(t.span, format!("Expected '{{' or '---', got {}", token_desc(&t, self.src)));
        }
        let body = self.block()?;
        Ok(ProcLit { span: start.to(body.span), cc, params, result, diverging, body: Some(body) })
    }

    fn type_expr_or_any(&mut self, variadic: bool) -> PResult<Expr> {
        if variadic && self.kind() == Tok::Ident && self.text(self.cur()) == "any" {
            let t = self.advance();
            return Ok(self.new_expr(t.span, ExprKind::Ident("any".into())));
        }
        self.type_expr()
    }

    fn type_expr(&mut self) -> PResult<Expr> {
        let t = self.cur();
        match t.kind {
            Tok::Ident => {
                self.advance();
                if self.kind() == Tok::Period {
                    return self.unsupported(t.span.to(self.cur().span), "package-qualified types");
                }
                Ok(self.new_expr(t.span, ExprKind::Ident(self.text(t).to_string())))
            }
            Tok::OpenParen => {
                self.advance();
                let inner = self.type_expr()?;
                self.expect(Tok::CloseParen, "')'")?;
                Ok(inner)
            }
            Tok::Caret => self.unsupported(t.span, "pointer types"),
            Tok::OpenBracket => self.unsupported(t.span, "array, slice and dynamic array types"),
            Tok::Struct | Tok::Enum | Tok::Union | Tok::BitSet | Tok::BitField | Tok::Map | Tok::Matrix | Tok::Distinct => {
                self.unsupported(t.span, &format!("'{}' types", self.text(t)))
            }
            Tok::Proc => self.unsupported(t.span, "procedure types"),
            Tok::Typeid => self.unsupported(t.span, "typeid"),
            Tok::Dollar => self.unsupported(t.span, "polymorphic types"),
            Tok::Hash => self.unsupported(t.span, "type directives"),
            _ => self.syntax(t.span, format!("Expected a type, got {}", token_desc(&t, self.src))),
        }
    }

    // ---------------------------------------------------------------- statements

    fn block(&mut self) -> PResult<Block> {
        let open = self.expect(Tok::OpenBrace, "'{'")?;
        let mut stmts = Vec::new();
        loop {
            match self.kind() {
                Tok::CloseBrace => break,
                Tok::Eof => return self.syntax(self.cur().span, "Expected '}', got end of file"),
                Tok::Semicolon => {
                    self.advance();
                }
                _ => {
                    let s = self.stmt()?;
                    stmts.push(s);
                    self.expect_semi()?;
                }
            }
        }
        let close = self.advance();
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

    fn stmt(&mut self) -> PResult<Stmt> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return self.too_deep(self.cur().span);
        }
        let r = self.stmt_inner();
        self.depth -= 1;
        r
    }

    fn stmt_inner(&mut self) -> PResult<Stmt> {
        let t = self.cur();
        match t.kind {
            Tok::OpenBrace => {
                let b = self.block()?;
                Ok(Stmt { span: b.span, kind: StmtKind::Block(b) })
            }
            Tok::If => self.if_stmt(),
            Tok::For => self.for_stmt(None),
            Tok::Switch => self.switch_stmt(None),
            Tok::Return => {
                self.advance();
                let value = if matches!(self.kind(), Tok::Semicolon | Tok::CloseBrace | Tok::Eof) { None } else { Some(self.expr()?) };
                if self.kind() == Tok::Comma {
                    return self.unsupported(self.cur().span, "returning multiple values");
                }
                Ok(Stmt { span: t.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize)), kind: StmtKind::Return(value) })
            }
            Tok::Break | Tok::Continue => {
                self.advance();
                let label = if self.kind() == Tok::Ident { Some(self.ident()?) } else { None };
                let kind = if t.kind == Tok::Break { StmtKind::Break(label) } else { StmtKind::Continue(label) };
                Ok(Stmt { span: t.span, kind })
            }
            Tok::Fallthrough => {
                self.advance();
                Ok(Stmt { span: t.span, kind: StmtKind::Fallthrough })
            }
            Tok::Defer => self.unsupported(t.span, "'defer'"),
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
                } else if matches!(after, Tok::If | Tok::OpenBrace) {
                    let label = self.ident()?;
                    self.advance();
                    let stmt = self.stmt()?;
                    Ok(Stmt { span: t.span.to(stmt.span), kind: StmtKind::Labeled { label, stmt: Box::new(stmt) } })
                } else {
                    self.simple_stmt()
                }
            }
            _ => self.simple_stmt(),
        }
    }

    fn simple_stmt(&mut self) -> PResult<Stmt> {
        let start = self.cur().span;
        let lhs = self.expr_list()?;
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
            self.advance();
            let rhs = self.expr_list()?;
            return Ok(Stmt { span: end(self), kind: StmtKind::Assign { lhs, op, op_span: t.span, rhs } });
        }
        match t.kind {
            Tok::Colon => {
                let mut names = Vec::new();
                for e in &lhs {
                    match &e.kind {
                        ExprKind::Ident(n) => names.push(Name { name: n.clone(), span: e.span }),
                        _ => return self.syntax(e.span, "Expected an identifier on the left of a declaration"),
                    }
                }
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
                let mut values = Vec::new();
                if matches!(self.kind(), Tok::Eq | Tok::Colon) {
                    self.advance();
                    if is_const && self.kind() == Tok::Proc {
                        return self.unsupported(self.cur().span, "nested procedures");
                    }
                    values = self.expr_list()?;
                }
                let kind = if is_const { StmtKind::Const { names, ty, values } } else { StmtKind::Var { names, ty, values } };
                Ok(Stmt { span: end(self), kind })
            }
            Tok::Increment | Tok::Decrement => self.syntax(t.span, "The '++' and '--' operators are not allowed in Odin"),
            _ => {
                if lhs.len() > 1 {
                    return self.syntax(lhs[1].span, "Expected 1 expression");
                }
                let e = lhs.into_iter().next().unwrap();
                Ok(Stmt { span: e.span, kind: StmtKind::Expr(e) })
            }
        }
    }

    fn if_stmt(&mut self) -> PResult<Stmt> {
        let kw = self.expect(Tok::If, "'if'")?;
        let first = self.simple_stmt()?;
        let (init, cond) = if self.kind() == Tok::Semicolon && !self.cur().newline {
            self.advance();
            (Some(Box::new(first)), self.expr()?)
        } else {
            match first.kind {
                StmtKind::Expr(e) => (None, e),
                _ => return self.syntax(first.span, "Expected a boolean expression as the 'if' condition"),
            }
        };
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
                Some(Box::new(r?))
            } else {
                let b = self.body()?;
                Some(Box::new(Stmt { span: b.span, kind: StmtKind::Block(b) }))
            }
        } else {
            None
        };
        let span = kw.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
        Ok(Stmt { span, kind: StmtKind::If { init, cond, then_, else_ } })
    }

    fn range_after(&mut self, lo: Expr) -> PResult<(Expr, Expr, bool)> {
        let t = self.cur();
        let inclusive = match t.kind {
            Tok::RangeHalf => false,
            Tok::RangeFull => true,
            Tok::Ellipsis => return self.syntax(t.span, "'..' is not a valid range operator; use '..<' or '..='"),
            _ => return self.unsupported(lo.span, "iterating over values other than integer ranges"),
        };
        self.advance();
        let hi = self.binary(3)?;
        Ok((lo, hi, inclusive))
    }

    fn for_stmt(&mut self, label: Option<Name>) -> PResult<Stmt> {
        let kw = self.expect(Tok::For, "'for'")?;
        let fin = |p: &Self| kw.span.to(Span::new(p.prev_end() as usize, p.prev_end() as usize));
        if self.kind() == Tok::OpenBrace {
            let body = self.block()?;
            return Ok(Stmt { span: fin(self), kind: StmtKind::For { label, init: None, cond: None, post: None, body } });
        }
        // Range loop: `for x in a..<b`, `for in a..<b`.
        let is_range = self.kind() == Tok::In
            || (self.kind() == Tok::Ident && self.peek(1).kind == Tok::In)
            || (self.kind() == Tok::Ident && self.peek(1).kind == Tok::Comma);
        if is_range {
            let var = if self.kind() == Tok::Ident { Some(self.ident()?) } else { None };
            if self.kind() == Tok::Comma {
                return self.unsupported(self.cur().span, "two-variable range loops");
            }
            self.expect(Tok::In, "'in'")?;
            let lo = self.binary(3)?;
            let (lo, hi, inclusive) = self.range_after(lo)?;
            let body = self.body()?;
            return Ok(Stmt { span: fin(self), kind: StmtKind::ForRange { label, var, lo, hi, inclusive, body } });
        }
        let mut init = None;
        if self.kind() != Tok::Semicolon {
            let s = self.simple_stmt()?;
            if self.kind() != Tok::Semicolon || self.cur().newline {
                // `for cond { ... }`
                let cond = match s.kind {
                    StmtKind::Expr(e) => e,
                    _ => return self.syntax(s.span, "Expected a boolean expression as the 'for' condition"),
                };
                let body = self.body()?;
                return Ok(Stmt { span: fin(self), kind: StmtKind::For { label, init: None, cond: Some(cond), post: None, body } });
            }
            init = Some(Box::new(s));
        }
        self.expect(Tok::Semicolon, "';'")?;
        let cond = if self.kind() == Tok::Semicolon { None } else { Some(self.expr()?) };
        self.expect(Tok::Semicolon, "';'")?;
        let post = if self.kind() == Tok::OpenBrace { None } else { Some(Box::new(self.simple_stmt()?)) };
        let body = self.body()?;
        Ok(Stmt { span: fin(self), kind: StmtKind::For { label, init, cond, post, body } })
    }

    fn switch_stmt(&mut self, label: Option<Name>) -> PResult<Stmt> {
        let kw = self.expect(Tok::Switch, "'switch'")?;
        let mut init = None;
        let mut tag = None;
        if self.kind() != Tok::OpenBrace {
            if self.kind() == Tok::In || self.peek(1).kind == Tok::In {
                return self.unsupported(self.cur().span, "type switches");
            }
            let s = self.simple_stmt()?;
            if self.kind() == Tok::Semicolon && !self.cur().newline {
                self.advance();
                init = Some(Box::new(s));
                if self.kind() != Tok::OpenBrace {
                    tag = Some(self.expr()?);
                }
            } else {
                match s.kind {
                    StmtKind::Expr(e) => tag = Some(e),
                    _ => return self.syntax(s.span, "Expected an expression as the 'switch' tag"),
                }
            }
        }
        self.skip_newline_for_literal();
        self.expect(Tok::OpenBrace, "'{'")?;
        let mut clauses = Vec::new();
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
                    let mut items = Vec::new();
                    while self.kind() != Tok::Colon {
                        let lo = self.binary(3)?;
                        if matches!(self.kind(), Tok::RangeHalf | Tok::RangeFull | Tok::Ellipsis) {
                            let (lo, hi, inclusive) = self.range_after(lo)?;
                            items.push(CaseItem::Range { lo, hi, inclusive });
                        } else {
                            items.push(CaseItem::Single(lo));
                        }
                        if self.kind() == Tok::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect(Tok::Colon, "':' after case")?;
                    let mut body = Vec::new();
                    loop {
                        match self.kind() {
                            Tok::Case | Tok::CloseBrace | Tok::Eof => break,
                            Tok::Semicolon => {
                                self.advance();
                            }
                            _ => {
                                body.push(self.stmt()?);
                                self.expect_semi()?;
                            }
                        }
                    }
                    clauses.push(CaseClause { items, body, span: ct.span });
                }
                _ => {
                    let t = self.cur();
                    return self.syntax(t.span, format!("Expected 'case', got {}", token_desc(&t, self.src)));
                }
            }
        }
        let span = kw.span.to(Span::new(self.prev_end() as usize, self.prev_end() as usize));
        Ok(Stmt { span, kind: StmtKind::Switch { label, init, tag, clauses } })
    }

    // ---------------------------------------------------------------- expressions

    fn expr_list(&mut self) -> PResult<Vec<Expr>> {
        let mut v = vec![self.expr()?];
        while self.kind() == Tok::Comma {
            self.advance();
            v.push(self.expr()?);
        }
        Ok(v)
    }

    pub fn expr(&mut self) -> PResult<Expr> {
        let e = self.binary(1)?;
        if self.heights[e.id as usize] > MAX_EXPR_HEIGHT {
            return self.too_deep(e.span);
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

    fn binary(&mut self, prec_in: i32) -> PResult<Expr> {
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
                    let span = x.span.to(b.span);
                    x = self.new_expr(span, ExprKind::Ternary { cond: Box::new(x), then_: Box::new(a), else_: Box::new(b) });
                    continue;
                }
                Tok::If => {
                    self.advance();
                    let cond = self.expr()?;
                    self.expect(Tok::Else, "'else' in ternary expression")?;
                    let b = self.expr()?;
                    let span = x.span.to(b.span);
                    x = self.new_expr(span, ExprKind::Ternary { cond: Box::new(cond), then_: Box::new(x), else_: Box::new(b) });
                    continue;
                }
                Tok::When => return self.unsupported(t.span, "'when' ternary expressions"),
                Tok::OrElse => return self.unsupported(t.span, "'or_else'"),
                Tok::In | Tok::NotIn => return self.unsupported(t.span, "'in'/'not_in' expressions"),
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
                _ => unreachable!(),
            };
            self.advance();
            let y = self.binary(prec + 1)?;
            let span = x.span.to(y.span);
            x = self.new_expr(span, ExprKind::Binary { op, op_span: t.span, l: Box::new(x), r: Box::new(y) });
        }
    }

    fn unary(&mut self) -> PResult<Expr> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return self.too_deep(self.cur().span);
        }
        let r = self.unary_inner();
        self.depth -= 1;
        r
    }

    fn unary_inner(&mut self) -> PResult<Expr> {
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
            let span = t.span.to(x.span);
            return Ok(self.new_expr(span, ExprKind::Unary { op, x: Box::new(x) }));
        }
        match t.kind {
            Tok::And => return self.unsupported(t.span, "taking addresses ('&')"),
            Tok::Caret => return self.unsupported(t.span, "pointer types"),
            Tok::Cast => {
                self.advance();
                self.expect(Tok::OpenParen, "'(' after cast")?;
                self.enter_parens();
                let ty = self.type_expr()?;
                self.level -= 1;
                self.expect(Tok::CloseParen, "')'")?;
                let x = self.unary()?;
                let span = t.span.to(x.span);
                return Ok(self.new_expr(span, ExprKind::Cast { ty: Box::new(ty), x: Box::new(x) }));
            }
            Tok::Transmute => return self.unsupported(t.span, "'transmute'"),
            Tok::AutoCast => return self.unsupported(t.span, "'auto_cast'"),
            _ => {}
        }
        let mut x = self.primary()?;
        loop {
            match self.kind() {
                Tok::OpenParen => {
                    self.advance();
                    self.enter_parens();
                    let mut args = Vec::new();
                    loop {
                        if self.kind() == Tok::CloseParen {
                            break;
                        }
                        if self.kind() == Tok::Ellipsis {
                            return self.unsupported(self.cur().span, "spread arguments");
                        }
                        let a = self.expr()?;
                        if self.kind() == Tok::Eq {
                            return self.unsupported(a.span, "named arguments");
                        }
                        args.push(a);
                        if self.kind() == Tok::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.level -= 1;
                    let close = self.expect(Tok::CloseParen, "')'")?;
                    let span = x.span.to(close.span);
                    x = self.new_expr(span, ExprKind::Call { callee: Box::new(x), args });
                }
                Tok::Period => return self.unsupported(self.cur().span, "selector expressions ('.')"),
                Tok::OpenBracket => return self.unsupported(self.cur().span, "indexing and slicing"),
                Tok::Caret => return self.unsupported(self.cur().span, "pointer dereference"),
                Tok::Question => {
                    // `x.?` is handled by Period; a bare '?' here is the ternary operator.
                    return Ok(x);
                }
                _ => return Ok(x),
            }
        }
    }

    fn primary(&mut self) -> PResult<Expr> {
        let t = self.cur();
        let text = self.text(t);
        let kind = match t.kind {
            Tok::Ident => ExprKind::Ident(text.to_string()),
            Tok::Int => ExprKind::Int(lexer::parse_int(text).map_err(|e| Diag::new(t.span, Category::Syntax, e))?),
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
                        Some(v) => ExprKind::HexFloat(v.to_bits()),
                        None => return self.unsupported(t.span, "hexadecimal float literals other than f32/f64 bit patterns of quiet values"),
                    }
                } else {
                    ExprKind::Float(text.to_string())
                }
            }
            Tok::Imag => return self.unsupported(t.span, "imaginary literals"),
            Tok::Rune => ExprKind::Rune(lexer::decode_rune(text).map_err(|e| Diag::new(t.span, Category::Syntax, e))?),
            Tok::Str => ExprKind::Str(lexer::decode_string(text).map_err(|e| Diag::new(t.span, Category::Syntax, e))?),
            Tok::OpenParen => {
                self.advance();
                self.enter_parens();
                let inner = self.expr()?;
                self.level -= 1;
                let close = self.expect(Tok::CloseParen, "')'")?;
                let span = t.span.to(close.span);
                return Ok(self.new_expr(span, ExprKind::Paren(Box::new(inner))));
            }
            Tok::Proc => return self.unsupported(t.span, "procedure literals as values"),
            Tok::Context => return self.unsupported(t.span, "'context'"),
            Tok::Hash => return self.unsupported(t.span, "directives"),
            Tok::Period => return self.unsupported(t.span, "implicit selector expressions"),
            Tok::OpenBracket
            | Tok::Struct
            | Tok::Enum
            | Tok::Union
            | Tok::Map
            | Tok::BitSet
            | Tok::BitField
            | Tok::Matrix
            | Tok::Distinct
            | Tok::Typeid
            | Tok::Dollar => {
                return self.unsupported(t.span, "composite types and literals");
            }
            Tok::Uninit => return self.unsupported(t.span, "'---' (uninitialized values)"),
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
        let ExprKind::Binary { op, .. } = &value.kind else { panic!() };
        assert_eq!(*op, BinaryOp::Add);
    }

    #[test]
    fn unsupported_is_not_syntax() {
        let e = parse_file("package main\nmain :: proc() { defer foo() }\n").unwrap_err();
        assert_eq!(e.cat, Category::Unsupported);
    }
}
