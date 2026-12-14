use crate::{
    ast::*,
    diagnostics::{Diagnostic, Phase},
    lexer::{self, Kind, Token},
};

/// Parse source without performing name resolution or type checking.
pub fn parse(text: &str) -> Result<Program, Diagnostic> {
    let tokens = lexer::lex(text)?;
    Parser {
        text,
        tokens,
        pos: 0,
        depth: 0,
        nodes: 0,
        statement_depth: 0,
        type_annotations: Vec::new(),
        type_depth: 0,
    }
    .program()
}

struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
    nodes: usize,
    statement_depth: usize,
    type_annotations: Vec<Name>,
    type_depth: usize,
}
impl Parser<'_> {
    fn current(&self) -> &Token {
        &self.tokens[self.pos]
    }
    fn at(&self, kind: Kind) -> bool {
        self.current().kind == kind
    }
    fn take(&mut self) -> Token {
        let t = self.current().clone();
        if t.kind != Kind::Eof {
            self.pos += 1;
        }
        t
    }
    fn eat(&mut self, kind: Kind) -> bool {
        if self.at(kind) {
            self.take();
            true
        } else {
            false
        }
    }
    fn error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(Phase::Syntax, self.current().span, message)
    }
    fn expect(&mut self, kind: Kind) -> Result<Token, Diagnostic> {
        if self.at(kind) {
            Ok(self.take())
        } else {
            Err(self.error(format!(
                "expected {kind:?}, found {:?}",
                self.current().kind
            )))
        }
    }
    fn name(&mut self) -> Result<Name, Diagnostic> {
        let token = self.expect(Kind::Ident)?;
        Ok(Name {
            text: self.text[token.span.start..token.span.end].into(),
            span: token.span,
        })
    }
    fn decimal(&mut self) -> Result<Name, Diagnostic> {
        let token = self.expect(Kind::Integer)?;
        let text = &self.text[token.span.start..token.span.end];
        let number = text.parse::<usize>().map_err(|_| {
            Diagnostic::new(
                Phase::Syntax,
                token.span,
                "decimal length/index is unrepresentable",
            )
        })?;
        Ok(Name {
            text: number.to_string(),
            span: token.span,
        })
    }
    fn projection(&mut self) -> Result<Projection, Diagnostic> {
        if self.eat(Kind::Dot) {
            Ok(Projection::Field(self.name()?))
        } else {
            self.expect(Kind::LBracket)?;
            let index = self.decimal()?;
            self.expect(Kind::RBracket)?;
            Ok(Projection::Index(index))
        }
    }
    fn type_annotation(&mut self) -> Result<Name, Diagnostic> {
        if self.type_depth > crate::aggregate::MAX_DEPTH {
            return Err(self.error("type annotation depth resource limit exceeded"));
        }
        self.type_depth += 1;
        let ty = if self.at(Kind::Amp) {
            let start = self.take().span;
            let mutable = self.eat(Kind::Mut);
            let base = self.type_annotation()?;
            Name {
                text: format!("&{}{}", if mutable { "mut " } else { "" }, base.text),
                span: start.through(base.span),
            }
        } else if self.at(Kind::LBracket) {
            let start = self.take().span;
            let element = self.type_annotation()?;
            self.expect(Kind::Semi)?;
            let length = self.decimal()?;
            let end = self.expect(Kind::RBracket)?.span;
            Name {
                text: format!("[{};{}]", element.text, length.text),
                span: start.through(end),
            }
        } else {
            self.name()?
        };
        self.type_depth -= 1;
        self.type_annotations.push(ty.clone());
        Ok(ty)
    }
    fn program(mut self) -> Result<Program, Diagnostic> {
        let mut functions = Vec::new();
        let mut structs = Vec::new();
        while !self.at(Kind::Eof) {
            let copy = self.at(Kind::Ident)
                && &self.text[self.current().span.start..self.current().span.end] == "copy"
                && self
                    .tokens
                    .get(self.pos + 1)
                    .is_some_and(|t| t.kind == Kind::Struct);
            if copy {
                self.take();
            }
            if self.eat(Kind::Struct) {
                let name = self.name()?;
                self.expect(Kind::LBrace)?;
                let mut fields = Vec::new();
                while !self.at(Kind::RBrace) {
                    let name = self.name()?;
                    self.expect(Kind::Colon)?;
                    let ty = self.type_annotation()?;
                    fields.push(Parameter { name, ty });
                    if !self.eat(Kind::Comma) {
                        break;
                    }
                }
                self.expect(Kind::RBrace)?;
                structs.push(Struct { copy, name, fields });
            } else if self.at(Kind::Drop) {
                let start = self.take().span;
                let target = self.name()?;
                self.expect(Kind::LParen)?;
                let receiver = self.name()?;
                self.expect(Kind::RParen)?;
                let body = self.block()?;
                functions.push(Function {
                    destructor: Some(target.clone()),
                    name: Name {
                        text: format!("$drop_{}", target.text),
                        span: target.span,
                    },
                    parameters: vec![Parameter {
                        name: receiver,
                        ty: target,
                    }],
                    result: Name {
                        text: "unit".into(),
                        span: start,
                    },
                    return_origin: None,
                    return_field: Vec::new(),
                    span: start.through(body.span),
                    body: body.statements,
                });
            } else {
                functions.push(self.function()?);
            }
        }
        Ok(Program {
            functions,
            structs,
            type_annotations: self.type_annotations,
        })
    }
    fn function(&mut self) -> Result<Function, Diagnostic> {
        let start = self.expect(Kind::Fn)?.span;
        let name = self.name()?;
        self.expect(Kind::LParen)?;
        let mut parameters = Vec::new();
        if !self.at(Kind::RParen) {
            loop {
                let name = self.name()?;
                self.expect(Kind::Colon)?;
                let ty = self.type_annotation()?;
                parameters.push(Parameter { name, ty });
                if !self.eat(Kind::Comma) || self.at(Kind::RParen) {
                    break;
                }
            }
        }
        self.expect(Kind::RParen)?;
        self.expect(Kind::Arrow)?;
        let result = self.type_annotation()?;
        // Contextual keyword: existing identifiers named `from` remain valid.
        let return_origin = if self.at(Kind::Ident)
            && &self.text[self.current().span.start..self.current().span.end] == "from"
        {
            self.take();
            Some(self.name()?)
        } else {
            None
        };
        let mut return_field = Vec::new();
        while return_origin.is_some() && (self.at(Kind::Dot) || self.at(Kind::LBracket)) {
            if return_field.len() >= crate::aggregate::MAX_DEPTH {
                return Err(self.error("projection path resource limit exceeded (64)"));
            }
            return_field.push(self.projection()?);
        }
        self.expect(Kind::LBrace)?;
        let mut body = Vec::new();
        while !self.at(Kind::RBrace) {
            if self.at(Kind::Eof) {
                return Err(self.error("expected statement or '}', found end of input"));
            }
            body.push(self.statement()?);
        }
        let end = self.take().span;
        Ok(Function {
            destructor: None,
            name,
            parameters,
            result,
            return_origin,
            return_field,
            body,
            span: start.through(end),
        })
    }
    fn statement(&mut self) -> Result<Statement, Diagnostic> {
        if self.statement_depth >= 64 {
            return Err(self.error("statement nesting exceeds the frontend limit (64)"));
        }
        self.statement_depth += 1;
        let result = self.statement_inner();
        self.statement_depth -= 1;
        result
    }
    fn block(&mut self) -> Result<Block, Diagnostic> {
        let start = self.expect(Kind::LBrace)?.span;
        let mut statements = Vec::new();
        while !self.at(Kind::RBrace) {
            if self.at(Kind::Eof) {
                return Err(self.error("expected statement or '}', found end of input"));
            }
            statements.push(self.statement()?);
        }
        let end = self.take().span;
        Ok(Block {
            statements,
            span: start.through(end),
        })
    }
    fn statement_inner(&mut self) -> Result<Statement, Diagnostic> {
        let start = self.current().span;
        if self.at(Kind::LBrace) {
            let block = self.block()?;
            return Ok(Statement {
                span: block.span,
                kind: StatementKind::Block(block),
            });
        }
        if self.at(Kind::While) || self.at(Kind::Loop) {
            let conditional = self.take().kind == Kind::While;
            let condition = if conditional {
                Some(self.expression(0)?)
            } else {
                None
            };
            let body = self.block()?;
            let span = start.through(body.span);
            return Ok(Statement {
                kind: match condition {
                    Some(condition) => StatementKind::While { condition, body },
                    None => StatementKind::Loop(body),
                },
                span,
            });
        }
        if self.eat(Kind::If) {
            let condition = self.expression(0)?;
            let then_block = self.block()?;
            let otherwise = if self.eat(Kind::Else) {
                if !self.at(Kind::If) && !self.at(Kind::LBrace) {
                    return Err(self.error("expected 'if' or lexical block after 'else'"));
                }
                Some(Box::new(self.statement()?))
            } else {
                None
            };
            let end = otherwise.as_ref().map_or(then_block.span, |s| s.span);
            return Ok(Statement {
                kind: StatementKind::If {
                    condition,
                    then_block,
                    otherwise,
                },
                span: start.through(end),
            });
        }
        let kind = if self.at(Kind::Let) || self.at(Kind::Var) {
            let mutable = self.take().kind == Kind::Var;
            let name = self.name()?;
            self.expect(Kind::Colon)?;
            let ty = self.type_annotation()?;
            let value = if self.eat(Kind::Eq) {
                Some(self.expression(0)?)
            } else {
                None
            };
            StatementKind::Binding {
                mutable,
                name,
                ty,
                value,
            }
        } else if self.eat(Kind::Drop) {
            StatementKind::Drop(self.expression(0)?)
        } else if self.eat(Kind::Break) {
            StatementKind::Break
        } else if self.eat(Kind::Continue) {
            StatementKind::Continue
        } else if self.eat(Kind::Return) {
            StatementKind::Return(if self.at(Kind::Semi) {
                None
            } else {
                Some(self.expression(0)?)
            })
        } else if self.at(Kind::Ident)
            && self
                .tokens
                .get(self.pos + 1)
                .is_some_and(|t| t.kind == Kind::Eq)
        {
            let name = self.name()?;
            self.expect(Kind::Eq)?;
            StatementKind::Assign {
                name,
                value: self.expression(0)?,
            }
        } else {
            let expr = self.expression(0)?;
            if self.eat(Kind::Eq) {
                StatementKind::Write {
                    target: expr,
                    value: self.expression(0)?,
                }
            } else {
                if !matches!(expr.kind, ExprKind::Call { .. }) {
                    return Err(Diagnostic::new(
                        Phase::Syntax,
                        expr.span,
                        "only direct function calls may be expression statements",
                    ));
                }
                StatementKind::Call(expr)
            }
        };
        let end = self.expect(Kind::Semi)?.span;
        Ok(Statement {
            kind,
            span: start.through(end),
        })
    }
    fn expression(&mut self, min: u8) -> Result<Expr, Diagnostic> {
        if self.depth == 0 {
            self.nodes = 0;
        }
        self.nodes += 1;
        if self.nodes > 512 {
            return Err(self.error("expression exceeds the frontend size limit (512 nodes)"));
        }
        // Bound syntax depth before recursive parsing, checking, debug printing or drop.
        if self.depth >= 128 {
            return Err(self.error("expression nesting exceeds the frontend limit (128)"));
        }
        self.depth += 1;
        let result = self.expression_inner(min);
        self.depth -= 1;
        result
    }
    fn expression_inner(&mut self, min: u8) -> Result<Expr, Diagnostic> {
        let token = self.take();
        let mut left = match token.kind {
            Kind::Amp | Kind::Star => {
                let mutable = token.kind == Kind::Amp && self.eat(Kind::Mut);
                let operand = self.expression(7)?;
                let span = token.span.through(operand.span);
                Expr {
                    kind: if token.kind == Kind::Amp {
                        ExprKind::Borrow {
                            mutable,
                            operand: Box::new(operand),
                        }
                    } else {
                        ExprKind::Deref(Box::new(operand))
                    },
                    span,
                }
            }
            Kind::Integer => Expr {
                kind: ExprKind::Integer(self.text[token.span.start..token.span.end].into()),
                span: token.span,
            },
            Kind::True | Kind::False => Expr {
                kind: ExprKind::Boolean(token.kind == Kind::True),
                span: token.span,
            },
            Kind::Ident => {
                let name = Name {
                    text: self.text[token.span.start..token.span.end].into(),
                    span: token.span,
                };
                if self.at(Kind::LBrace)
                    && self
                        .tokens
                        .get(self.pos + 2)
                        .is_some_and(|t| t.kind == Kind::Colon)
                {
                    self.take();
                    let mut fields = Vec::new();
                    while !self.at(Kind::RBrace) {
                        let field = self.name()?;
                        self.expect(Kind::Colon)?;
                        let value = self.expression(0)?;
                        fields.push((field, value));
                        if !self.eat(Kind::Comma) {
                            break;
                        }
                    }
                    let end = self.expect(Kind::RBrace)?.span;
                    Expr {
                        span: token.span.through(end),
                        kind: ExprKind::Construct { name, fields },
                    }
                } else if self.eat(Kind::LParen) {
                    let mut arguments = Vec::new();
                    if !self.at(Kind::RParen) {
                        loop {
                            arguments.push(self.expression(0)?);
                            if !self.eat(Kind::Comma) {
                                break;
                            }
                        }
                    }
                    let end = self.expect(Kind::RParen)?.span;
                    Expr {
                        kind: ExprKind::Call { name, arguments },
                        span: token.span.through(end),
                    }
                } else {
                    Expr {
                        kind: ExprKind::Name(name),
                        span: token.span,
                    }
                }
            }
            Kind::LBracket => {
                let mut elements = Vec::new();
                while !self.at(Kind::RBracket) {
                    elements.push(self.expression(0)?);
                    if !self.eat(Kind::Comma) {
                        break;
                    }
                }
                let end = self.expect(Kind::RBracket)?.span;
                Expr {
                    kind: ExprKind::Array(elements),
                    span: token.span.through(end),
                }
            }
            Kind::LParen => {
                let expr = self.expression(0)?;
                let end = self.expect(Kind::RParen)?.span;
                Expr {
                    kind: ExprKind::Group(Box::new(expr)),
                    span: token.span.through(end),
                }
            }
            Kind::Move => {
                let operand = self.expression(7)?;
                let span = token.span.through(operand.span);
                Expr {
                    kind: ExprKind::Move(Box::new(operand)),
                    span,
                }
            }
            Kind::Minus | Kind::Bang => {
                let operand = self.expression(7)?;
                let span = token.span.through(operand.span);
                Expr {
                    kind: ExprKind::Unary {
                        op: if token.kind == Kind::Minus {
                            UnaryOp::Negate
                        } else {
                            UnaryOp::Not
                        },
                        operand: Box::new(operand),
                    },
                    span,
                }
            }
            _ => {
                return Err(Diagnostic::new(
                    Phase::Syntax,
                    token.span,
                    format!("expected expression, found {:?}", token.kind),
                ));
            }
        };
        let mut chain = 0;
        while self.at(Kind::Dot) || self.at(Kind::LBracket) {
            chain += 1;
            self.nodes += 1;
            if chain > crate::aggregate::MAX_DEPTH {
                return Err(self.error("projection path resource limit exceeded (64)"));
            }
            if chain + self.depth >= 128 {
                return Err(self.error("expression nesting exceeds the frontend limit (128)"));
            }
            if self.nodes > 512 {
                return Err(self.error("expression exceeds the frontend size limit (512 nodes)"));
            }
            let field = self.projection()?;
            let span = left.span.through(field.span);
            left = Expr {
                kind: ExprKind::Field {
                    owner: Box::new(left),
                    field,
                },
                span,
            };
        }
        while let Some((op, precedence)) = binary(self.current().kind) {
            if precedence < min {
                break;
            }
            // A flat left-associated chain also creates a recursive AST.
            chain += 1;
            if chain + self.depth >= 128 {
                return Err(self.error("expression nesting exceeds the frontend limit (128)"));
            }
            self.take();
            let right = self.expression(precedence + 1)?;
            let span = left.span.through(right.span);
            self.nodes += 1;
            if self.nodes > 512 {
                return Err(self.error("expression exceeds the frontend size limit (512 nodes)"));
            }
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }
}

fn binary(kind: Kind) -> Option<(BinaryOp, u8)> {
    use BinaryOp::*;
    Some(match kind {
        Kind::OrOr => (ShortCircuitOr, 0),
        Kind::AndAnd => (ShortCircuitAnd, 1),
        Kind::EqEq => (Equal, 2),
        Kind::Ne => (NotEqual, 2),
        Kind::Lt => (Less, 3),
        Kind::Le => (LessEqual, 3),
        Kind::Gt => (Greater, 3),
        Kind::Ge => (GreaterEqual, 3),
        Kind::Plus => (Add, 4),
        Kind::Minus => (Subtract, 4),
        Kind::Star => (Multiply, 5),
        Kind::Slash => (Divide, 5),
        Kind::Percent => (Remainder, 5),
        _ => return None,
    })
}
