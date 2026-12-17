//! Cycles of file-scope `when`s (M5.5 hardening; upstream `find_global_when_cycles` and
//! `search_global_when_cycle`).
//!
//! A `when` condition may name something that another file-scope `when` declares, even a
//! predeclared name it shadows (`when size_of(uint) == 8 { int :: i32 }`). When such
//! `when`s depend on each other, upstream tries every choice of their branches and keeps the
//! choices in which every condition, evaluated with the chosen branches declared, picks its
//! own branch, and in which the `when`s can be decided in some order, each from the
//! declarations of earlier ones. Exactly one such choice is committed; none is a
//! "Contradictory" error and several an "Ambiguous" one.
//!
//! Vili finds the cycles from the syntax: the names in a condition (and, through constants
//! and variables declared outside any `when`, the names in their values) against the names
//! declared in each `when`'s branches. A choice is tried by checking the program's
//! file-scope declarations again with the branches of the cycle forced (`ProgramInfo::
//! when_trial`), then evaluating each forced condition while recording which `when`s
//! declared the names it used. Programs without such a cycle are not affected.

use super::*;

/// Upstream `MAX_SOURCES`: at most 2^8 choices are tried.
const MAX_CYCLE: usize = 8;

impl<'a> Checker<'a> {
    /// The file-scope `when`s (indices into `File::decls`) that depend on each other, one
    /// list per cycle, each in source order, the cycles ordered by their first `when`.
    fn when_cycles(&self) -> Vec<Vec<usize>> {
        let whens: Vec<usize> = self.file.top.iter().map(|&d| d as usize).filter(|&d| matches!(self.file.decls[d], Decl::When { .. })).collect();
        if whens.is_empty() {
            return Vec::new();
        }
        // Names declared outside any `when`, with the expressions that give their values.
        let mut plain: FxHashMap<(usize, String), Vec<ExprId>> = FxHashMap::default();
        for &d in &self.file.top {
            let d = d as usize;
            let pkg = self.file.decl_pkg(d);
            match &self.file.decls[d] {
                Decl::Const { name, ty, value, .. } => {
                    plain.entry((pkg, self.nm(name).to_string())).or_default().extend(ty.iter().copied().chain([*value]));
                }
                Decl::Var { names, ty, values, .. } => {
                    for n in self.file.list(*names) {
                        plain.entry((pkg, self.nm(n).to_string())).or_default().extend(ty.iter().copied().chain(self.file.list(*values).iter().copied()));
                    }
                }
                _ => {}
            }
        }
        // Who declares each name, per package.
        let mut declared_by: FxHashMap<(usize, String), Vec<usize>> = FxHashMap::default();
        for (i, &w) in whens.iter().enumerate() {
            let pkg = self.file.decl_pkg(w);
            let mut names = Vec::new();
            self.when_declared_names(w, &mut names);
            for n in names {
                let v = declared_by.entry((pkg, n)).or_default();
                if v.last() != Some(&i) {
                    v.push(i);
                }
            }
        }
        if declared_by.is_empty() {
            return Vec::new();
        }
        // Edges: a condition (through plain declarations) names what a `when` declares.
        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); whens.len()];
        for (i, &w) in whens.iter().enumerate() {
            let Decl::When { cond, .. } = &self.file.decls[w] else { unreachable!() };
            let pkg = self.file.decl_pkg(w);
            let mut seen: FxHashSet<String> = FxHashSet::default();
            let mut todo = self.expr_names(*cond);
            while let Some(n) = todo.pop() {
                if !seen.insert(n.clone()) {
                    continue;
                }
                if let Some(ws) = declared_by.get(&(pkg, n.clone())) {
                    for &j in ws {
                        if !edges[i].contains(&j) {
                            edges[i].push(j);
                        }
                    }
                }
                if let Some(es) = plain.get(&(pkg, n)) {
                    for &e in es {
                        todo.extend(self.expr_names(e));
                    }
                }
            }
        }
        if edges.iter().all(Vec::is_empty) {
            return Vec::new();
        }
        let mut cycles: Vec<Vec<usize>> = strongly_connected(&edges)
            .into_iter()
            .filter(|c| c.len() > 1 || edges[c[0]].contains(&c[0]))
            .map(|c| {
                let mut c: Vec<usize> = c.into_iter().map(|i| whens[i]).collect();
                c.sort_by_key(|&d| self.when_span(d).lo);
                c
            })
            .collect();
        cycles.sort_by_key(|c| self.when_span(c[0]).lo);
        cycles
    }

    /// The names a file-scope `when` may declare, in either branch, nested `when`s included.
    fn when_declared_names(&self, d: usize, out: &mut Vec<String>) {
        match &self.file.decls[d] {
            Decl::Const { name, .. } | Decl::Proc { name, .. } => out.push(self.nm(name).to_string()),
            Decl::Var { names, .. } => out.extend(self.file.list(*names).iter().map(|n| self.nm(n).to_string())),
            Decl::Import { name: Some(name), .. } | Decl::ForeignImport { name: Some(name), .. } => out.push(self.nm(name).to_string()),
            Decl::ForeignBlock { items, .. } => self.foreign_item_names(items, out),
            Decl::When { then_, else_, .. } => {
                for &b in then_.iter().chain(else_) {
                    self.when_declared_names(b as usize, out);
                }
            }
            _ => {}
        }
    }

    fn foreign_item_names(&self, items: &[ForeignItem], out: &mut Vec<String>) {
        for it in items {
            match it {
                ForeignItem::Proc { name, .. } | ForeignItem::Var { name, .. } => out.push(self.nm(name).to_string()),
                ForeignItem::When { then_, else_, .. } => {
                    self.foreign_item_names(then_, out);
                    self.foreign_item_names(else_, out);
                }
            }
        }
    }

    /// The identifiers of an expression, other than those after a `.` (selector fields and
    /// implicit selectors), from its source text.
    fn expr_names(&self, e: ExprId) -> Vec<String> {
        let span = self.file.expr(e).span;
        let text = match &self.prog.source {
            Some(src) => src.text.get(span.lo as usize..span.hi as usize).unwrap_or_default().to_string(),
            None => self.text(self.file.expr(e)),
        };
        let Ok(toks) = crate::lexer::tokenize(&text) else { return Vec::new() };
        let mut out = Vec::new();
        let mut after_dot = false;
        for t in &toks {
            if t.kind == crate::lexer::Tok::Ident && !after_dot {
                out.push(text[t.span.lo as usize..t.span.hi as usize].to_string());
            }
            after_dot = t.kind == crate::lexer::Tok::Period;
        }
        out
    }

    /// The `when` keyword of a file-scope `when`.
    fn when_span(&self, d: usize) -> Span {
        let Decl::When { span, .. } = &self.file.decls[d] else { unreachable!() };
        Span::new(span.lo as usize, span.lo as usize + 4)
    }

    /// Decides the cycles of file-scope `when`s before the other `when`s are decided: each
    /// cycle's single consistent choice is forced in `forced_whens` (upstream
    /// `search_global_when_cycle`). Trials do not search.
    pub(super) fn decide_when_cycles(&mut self) -> PResult<()> {
        if self.prog.when_trial.is_some() {
            return Ok(());
        }
        let cycles = self.when_cycles();
        let mut forced: Vec<(usize, bool)> = self.prog.forced_whens.clone();
        for cycle in cycles {
            let k = cycle.len();
            let at_span = self.when_span(cycle[0]);
            if k > MAX_CYCLE {
                return err(
                    at(at_span),
                    Category::InvalidOp,
                    format!(
                        "Too many combinations of global 'when' branches: {k} 'when's depend on each other, which gives 2^{k} combinations, more than {}",
                        1 << MAX_CYCLE
                    ),
                );
            }
            let mut consistent = Vec::new();
            for mask in 0u32..(1 << k) {
                let mut prog = self.prog.clone();
                prog.forced_whens = forced.clone();
                prog.forced_whens.extend(cycle.iter().enumerate().map(|(i, &d)| (d, mask & (1 << i) != 0)));
                prog.when_trial = Some(cycle.clone());
                if when_trial(self.file, &prog) {
                    consistent.push(mask);
                }
            }
            match consistent.as_slice() {
                [mask] => forced.extend(cycle.iter().enumerate().map(|(i, &d)| (d, mask & (1 << i) != 0))),
                [] => {
                    return err(at(at_span), Category::InvalidOp, "Contradictory global 'when' conditions: no choice of their branches is consistent");
                }
                many => {
                    return err(
                        at(at_span),
                        Category::InvalidOp,
                        format!("Ambiguous global 'when' conditions: {} choices of their branches are consistent", many.len()),
                    );
                }
            }
        }
        self.forced_whens = forced.into_iter().collect();
        Ok(())
    }

    /// In a trial, once the file-scope declarations are collected with the cycle's branches
    /// forced: whether every condition picks its forced branch, and the `when`s can be
    /// decided in some order from the declarations of earlier ones (upstream
    /// `try_global_when_choice`).
    pub(super) fn finish_when_trial(&mut self) -> bool {
        let Some(members) = self.prog.when_trial.clone() else { return false };
        // Each member's declarations, by the offset of their name.
        let mut owner: FxHashMap<u32, usize> = FxHashMap::default();
        for (i, &w) in members.iter().enumerate() {
            let mut spans = Vec::new();
            self.when_declared_spans(w, &mut spans);
            for lo in spans {
                owner.insert(lo, i);
            }
        }
        let mut used = vec![0u32; members.len()];
        for (i, &w) in members.iter().enumerate() {
            let Decl::When { cond, .. } = &self.file.decls[w] else { unreachable!() };
            let want = self.forced_whens.get(&w).copied().unwrap_or(false);
            self.when_owner = Some(owner.clone());
            self.when_used.set(0);
            let prev = self.enter_file(self.file.decl_file[w] as usize);
            let r = self.when_condition(self.ex(*cond));
            self.leave(prev);
            self.when_owner = None;
            used[i] = self.when_used.get();
            if r.ok() != Some(want) {
                return false;
            }
        }
        let all: u32 = (1u32 << members.len()) - 1;
        let mut decided = 0u32;
        loop {
            let before = decided;
            for (i, &u) in used.iter().enumerate() {
                if u & !decided == 0 {
                    decided |= 1 << i;
                }
            }
            if decided == before {
                break;
            }
        }
        decided == all
    }

    fn when_declared_spans(&self, d: usize, out: &mut Vec<u32>) {
        match &self.file.decls[d] {
            Decl::Const { name, .. } | Decl::Proc { name, .. } => out.push(name.span.lo),
            Decl::Var { names, .. } => out.extend(self.file.list(*names).iter().map(|n| n.span.lo)),
            Decl::Import { name: Some(name), .. } | Decl::ForeignImport { name: Some(name), .. } => out.push(name.span.lo),
            Decl::When { then_, else_, .. } => {
                for &b in then_.iter().chain(else_) {
                    self.when_declared_spans(b as usize, out);
                }
            }
            _ => {}
        }
    }

    /// Records the use of a name a cycle member declares (during `finish_when_trial`).
    pub(super) fn note_when_use(&self, s: SymId) {
        if let Some(owner) = &self.when_owner
            && let Some(&i) = owner.get(&self.out.syms[s].span.lo)
        {
            self.when_used.set(self.when_used.get() | 1 << i);
        }
    }
}

/// Runs the file-scope declarations of a program with a forced choice of a `when` cycle's
/// branches; whether the choice is consistent.
fn when_trial(file: &File, prog: &ProgramInfo) -> bool {
    let mut c = new_checker(file, prog);
    c.run().is_ok() && c.trial_consistent
}

/// Tarjan's strongly connected components of a small graph.
fn strongly_connected(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct T<'e> {
        edges: &'e [Vec<usize>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on: Vec<bool>,
        stack: Vec<usize>,
        next: usize,
        out: Vec<Vec<usize>>,
    }
    fn visit(t: &mut T, v: usize) {
        t.index[v] = Some(t.next);
        t.low[v] = t.next;
        t.next += 1;
        t.stack.push(v);
        t.on[v] = true;
        for &w in &t.edges[v] {
            match t.index[w] {
                None => {
                    visit(t, w);
                    t.low[v] = t.low[v].min(t.low[w]);
                }
                Some(iw) if t.on[w] => t.low[v] = t.low[v].min(iw),
                _ => {}
            }
        }
        if Some(t.low[v]) == t.index[v] {
            let mut c = Vec::new();
            while let Some(w) = t.stack.pop() {
                t.on[w] = false;
                c.push(w);
                if w == v {
                    break;
                }
            }
            t.out.push(c);
        }
    }
    let n = edges.len();
    let mut t = T { edges, index: vec![None; n], low: vec![0; n], on: vec![false; n], stack: Vec::new(), next: 0, out: Vec::new() };
    for v in 0..n {
        if t.index[v].is_none() && !t.edges[v].is_empty() {
            visit(&mut t, v);
        }
    }
    t.out
}
