use super::*;
use crate::patterns::{Access, Fields, Syntax, SyntaxKind as P};
impl Parser<'_> {
    pub(super) fn pattern(&mut self) -> Result<Syntax, Diagnostic> {
        let first = self.pattern_atom()?;
        let span = first.span;
        if !self.at(Kind::Pipe) {
            return Ok(first);
        }
        let mut choices = vec![first];
        while self.eat(Kind::Pipe) {
            self.pattern_charge()?;
            choices.push(self.pattern_atom()?);
        }
        let end = choices.last().unwrap().span;
        Ok(Syntax {
            kind: P::Or(choices),
            span: span.through(end),
        })
    }
    fn pattern_charge(&mut self) -> Result<(), Diagnostic> {
        self.pattern_nodes = self
            .pattern_nodes
            .checked_add(1)
            .filter(|n| *n <= crate::patterns::MAX_NODES)
            .ok_or_else(|| self.error("parsed pattern node resource limit exceeded (262144)"))?;
        Ok(())
    }
    fn nested_pattern(&mut self) -> Result<Syntax, Diagnostic> {
        self.nesting_limit()?;
        self.depth += 1;
        let out = self.pattern();
        self.depth -= 1;
        out
    }
    fn pattern_integer(&mut self) -> Result<(String, Span), Diagnostic> {
        let negative = self.eat(Kind::Minus);
        let t = self.expect(Kind::Integer)?;
        let s = &self.text[t.span.start..t.span.end];
        Ok((if negative { format!("-{s}") } else { s.into() }, t.span))
    }
    fn pattern_atom(&mut self) -> Result<Syntax, Diagnostic> {
        self.pattern_charge()?;
        let start = self.current().span;
        let kind = match self.current().kind {
            Kind::Integer | Kind::Minus => {
                let (a, _) = self.pattern_integer()?;
                if self.eat(Kind::Dot) {
                    self.expect(Kind::Dot)?;
                    self.expect(Kind::Eq)?;
                    let (b, _) = self.pattern_integer()?;
                    P::Range(a, b)
                } else {
                    P::Integer(a)
                }
            }
            Kind::True | Kind::False => P::Boolean(self.take().kind == Kind::True),
            Kind::LParen => {
                self.take();
                self.expect(Kind::RParen)?;
                P::Unit
            }
            Kind::LBracket => {
                self.take();
                let mut ps = vec![];
                while !self.at(Kind::RBracket) {
                    ps.push(self.nested_pattern()?);
                    if !self.eat(Kind::Comma) {
                        break;
                    }
                }
                self.expect(Kind::RBracket)?;
                P::Array(ps)
            }
            Kind::Ident => {
                let name = self.pattern_name()?;
                if name.text == "_" {
                    P::Wild
                } else if name.text == "ref" && (self.at(Kind::Ident) || self.at(Kind::Mut)) {
                    let access = if self.eat(Kind::Mut) {
                        Access::Exclusive
                    } else {
                        Access::Shared
                    };
                    P::Binding(self.pattern_name()?, access)
                } else if self.eat(Kind::Colon) {
                    self.expect(Kind::Colon)?;
                    let variant = self.name()?;
                    let fields = if self.eat(Kind::LParen) {
                        let mut ps = vec![];
                        while !self.at(Kind::RParen) {
                            ps.push(self.nested_pattern()?);
                            if !self.eat(Kind::Comma) {
                                break;
                            }
                        }
                        self.expect(Kind::RParen)?;
                        Fields::Positional(ps)
                    } else if self.eat(Kind::LBrace) {
                        Fields::Named(self.pattern_fields()?)
                    } else {
                        Fields::None
                    };
                    P::Variant {
                        nominal: name,
                        variant,
                        fields,
                    }
                } else if self.eat(Kind::LBrace) {
                    P::Struct {
                        name,
                        fields: self.pattern_fields()?,
                    }
                } else {
                    P::Binding(name, Access::Value)
                }
            }
            _ => return Err(self.error("expected structural, literal or binding pattern")),
        };
        let end = self.tokens[self.pos.saturating_sub(1)].span;
        Ok(Syntax {
            kind,
            span: start.through(end),
        })
    }
    fn pattern_fields(&mut self) -> Result<Vec<(Name, Syntax)>, Diagnostic> {
        let mut fields = vec![];
        while !self.at(Kind::RBrace) {
            let field = self.pattern_name()?;
            let p = if self.eat(Kind::Colon) {
                self.nested_pattern()?
            } else {
                self.pattern_charge()?;
                Syntax {
                    kind: P::Binding(field.clone(), Access::Value),
                    span: field.span,
                }
            };
            fields.push((field, p));
            if !self.eat(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::RBrace)?;
        Ok(fields)
    }
}
