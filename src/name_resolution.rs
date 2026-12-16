//! One lexical value-resolution pass for ordinary and required expressions.
use crate::{
    ast::*,
    diagnostics::{Diagnostic, Phase},
    semantic::Resolution,
    source::Span,
};
use std::collections::HashMap;

pub(crate) fn resolve(
    program: &Program,
    module: &HashMap<String, Resolution>,
) -> Result<HashMap<Span, Resolution>, Diagnostic> {
    let mut r = Resolver {
        module,
        scopes: vec![HashMap::new()],
        uses: HashMap::new(),
        next: 0,
    };
    for c in &program.constants {
        r.annotation(&c.ty);
        r.expression(&c.value);
    }
    for s in &program.statics {
        r.annotation(&s.ty);
        r.expression(&s.value);
    }
    for a in &program.assertions {
        r.expression(a);
    }
    for s in &program.structs {
        for f in &s.fields {
            r.annotation(&f.ty);
            if let Some(default) = &f.default {
                r.expression(default);
            }
        }
    }
    for f in &program.functions {
        r.scopes = vec![HashMap::new()];
        r.next = 0;
        // Parameters inhabit the function scope, including signature annotations
        // and return contracts. Runtime parameter values are never constants.
        for p in &f.parameters {
            r.declare(&p.name)?;
        }
        for p in &f.parameters {
            r.annotation(&p.ty);
        }
        r.annotation(&f.result);
        for projection in &f.return_field {
            if let ProjectionKind::Index(e) = &projection.kind {
                r.expression(e);
            }
        }
        r.statements(&f.body)?;
    }
    Ok(r.uses)
}
struct Resolver<'a> {
    module: &'a HashMap<String, Resolution>,
    scopes: Vec<HashMap<String, usize>>,
    uses: HashMap<Span, Resolution>,
    next: usize,
}
impl Resolver<'_> {
    fn name(&mut self, n: &Name) {
        let found = self
            .scopes
            .iter()
            .rev()
            .find_map(|s| s.get(&n.text))
            .map(|id| Resolution::Local(*id))
            .or_else(|| self.module.get(&n.text).cloned());
        if let Some(found) = found {
            self.uses.insert(n.span, found);
        }
    }
    fn declare(&mut self, n: &Name) -> Result<(), Diagnostic> {
        let scope = self.scopes.last_mut().expect("lexical scope");
        if scope.insert(n.text.clone(), self.next).is_some() {
            return Err(Diagnostic::new(
                Phase::Semantic,
                n.span,
                format!("duplicate declaration '{}'", n.text),
            ));
        }
        self.next += 1;
        Ok(())
    }
    fn annotation(&mut self, ty: &TypeAnnotation) {
        match &ty.kind {
            TypeAnnotationKind::Named(_) => {}
            TypeAnnotationKind::Reference { base, .. } => self.annotation(base),
            TypeAnnotationKind::Array { element, length } => {
                self.annotation(element);
                self.expression(length);
            }
        }
    }
    fn expression(&mut self, e: &Expr) {
        // Iterative even for flat expression chains. Field/type names are not
        // value names; children includes required index expressions.
        let mut pending = vec![e];
        while let Some(e) = pending.pop() {
            if let ExprKind::Name(n) | ExprKind::Call { name: n, .. } = &e.kind {
                self.name(n);
            }
            pending.extend(e.children().into_iter().rev());
        }
    }
    fn block(&mut self, b: &Block) -> Result<(), Diagnostic> {
        self.scopes.push(HashMap::new());
        self.statements(&b.statements)?;
        self.scopes.pop();
        Ok(())
    }
    fn statements(&mut self, ss: &[Statement]) -> Result<(), Diagnostic> {
        for s in ss {
            self.statement(s)?;
        }
        Ok(())
    }
    fn statement(&mut self, s: &Statement) -> Result<(), Diagnostic> {
        match &s.kind {
            StatementKind::Binding {
                name, ty, value, ..
            } => {
                self.annotation(ty);
                if let Some(e) = value {
                    self.expression(e);
                }
                self.declare(name)?;
            }
            StatementKind::Assign { name, value } => {
                self.name(name);
                self.expression(value);
            }
            StatementKind::Write { target, value } => {
                self.expression(target);
                self.expression(value);
            }
            StatementKind::Call(e) | StatementKind::Drop(e) => self.expression(e),
            StatementKind::Return(e) => {
                if let Some(e) = e {
                    self.expression(e);
                }
            }
            StatementKind::Block(b) | StatementKind::Loop(b) => self.block(b)?,
            StatementKind::While { condition, body } => {
                self.expression(condition);
                self.block(body)?;
            }
            StatementKind::If {
                condition,
                then_block,
                otherwise,
            } => {
                self.expression(condition);
                self.block(then_block)?;
                if let Some(s) = otherwise {
                    self.statement(s)?;
                }
            }
            StatementKind::Break | StatementKind::Continue => {}
        }
        Ok(())
    }
}
