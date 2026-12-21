use crate::{
    ast::*,
    diagnostics::{Diagnostic, Phase},
    lexer::{self, Kind, Token},
    source::Span,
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
        index_candidates: Vec::new(),
        required_constants: Vec::new(),
        constant_depth: 0,
        required_nodes: 0,
        pattern_bindings: 0,
        condition: false,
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
    type_annotations: Vec<TypeAnnotation>,
    type_depth: usize,
    index_candidates: Vec<std::sync::Arc<Expr>>,
    required_constants: Vec<std::sync::Arc<Expr>>,
    constant_depth: usize,
    required_nodes: usize,
    pattern_bindings: usize,
    condition: bool,
}
impl Parser<'_> {
    // These recursive paths can be nested inside one another. Independent limits
    // alone do not bound the native parser stack on supported platforms.
    fn nesting_limit(&self) -> Result<(), Diagnostic> {
        if self.depth + self.statement_depth + self.type_depth >= 64 {
            return Err(self.error("combined parser nesting resource limit exceeded (64)"));
        }
        Ok(())
    }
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
    fn pattern_name(&mut self) -> Result<Name, Diagnostic> {
        self.pattern_bindings = self
            .pattern_bindings
            .checked_add(1)
            .filter(|n| *n <= crate::enum_resources::MAX_WORK)
            .ok_or_else(|| {
                self.error("cumulative pattern metadata resource limit exceeded (262144)")
            })?;
        self.name()
    }
    fn required_expression(&mut self) -> Result<std::sync::Arc<Expr>, Diagnostic> {
        if self.constant_depth != 0 {
            return self.delimited_expression().map(std::sync::Arc::new);
        }
        let saved = self.nodes;
        self.nodes = 0;
        self.constant_depth = 1;
        let result = self.delimited_expression()?;
        self.required_nodes = self
            .required_nodes
            .checked_add(self.nodes)
            .filter(|n| *n <= crate::const_eval::MAX_WORK)
            .ok_or_else(|| {
                self.error("cumulative required constant parsing work limit exceeded (262144)")
            })?;
        self.nodes = saved;
        self.constant_depth = 0;
        let result = std::sync::Arc::new(result);
        self.required_constants.push(result.clone());
        Ok(result)
    }
    fn projection(&mut self, required: bool) -> Result<Projection, Diagnostic> {
        if self.eat(Kind::Dot) {
            let name = self.name()?;
            Ok(Projection {
                span: name.span,
                kind: ProjectionKind::Field(name),
            })
        } else {
            self.expect(Kind::LBracket)?;
            let candidate = !required && self.constant_depth == 0;
            let index = self.required_expression()?;
            if candidate {
                self.required_constants.pop();
                self.index_candidates.push(index.clone());
            }
            self.expect(Kind::RBracket)?;
            Ok(Projection {
                span: index.span,
                kind: ProjectionKind::Index(index),
            })
        }
    }
    fn type_annotation(&mut self) -> Result<TypeAnnotation, Diagnostic> {
        if self.type_depth > crate::aggregate::MAX_DEPTH {
            return Err(self.error("type annotation depth resource limit exceeded"));
        }
        self.nesting_limit()?;
        self.type_depth += 1;
        let ty = if self.at(Kind::Amp) {
            let start = self.take().span;
            let mutable = self.eat(Kind::Mut);
            let base = self.type_annotation()?;
            TypeAnnotation {
                span: start.through(base.span),
                kind: TypeAnnotationKind::Reference {
                    mutable,
                    base: Box::new(base),
                },
            }
        } else if self.at(Kind::LBracket) {
            let start = self.take().span;
            let element = self.type_annotation()?;
            self.expect(Kind::Semi)?;
            let length = self.required_expression()?;
            let end = self.expect(Kind::RBracket)?.span;
            TypeAnnotation {
                span: start.through(end),
                kind: TypeAnnotationKind::Array {
                    element: Box::new(element),
                    length,
                },
            }
        } else {
            TypeAnnotation::named(self.name()?)
        };
        self.type_depth -= 1;
        self.type_annotations.push(ty.clone());
        Ok(ty)
    }
    fn node_limit(&self) -> usize {
        if self.constant_depth != 0 {
            crate::const_eval::MAX_NODES
        } else {
            512
        }
    }
    fn size_error(&self) -> Diagnostic {
        self.error(format!(
            "expression exceeds the frontend size limit ({} nodes)",
            self.node_limit()
        ))
    }
    fn ast_depth(&self, expr: &Expr) -> Result<(), Diagnostic> {
        let mut pending = vec![(expr, 1usize)];
        while let Some((e, depth)) = pending.pop() {
            if depth > 128 {
                return Err(Diagnostic::new(
                    Phase::Syntax,
                    e.span,
                    "expression AST depth exceeds the frontend limit (128)",
                ));
            }
            pending.extend(e.children().into_iter().map(|c| (c, depth + 1)));
        }
        Ok(())
    }
    fn program(mut self) -> Result<Program, Diagnostic> {
        let mut statics = Vec::new();
        let mut constants = Vec::new();
        let mut assertions = Vec::new();
        let mut functions = Vec::new();
        let mut structs = Vec::new();
        let mut variant_count = 0usize;
        let mut payload_count = 0usize;
        while !self.at(Kind::Eof) {
            // Contextual only at module declaration position; existing identifiers survive.
            if self.at(Kind::Ident)
                && &self.text[self.current().span.start..self.current().span.end] == "static"
            {
                if statics.len() >= crate::static_data::MAX_STATICS {
                    return Err(self.error("static declaration resource limit exceeded (4096)"));
                }
                let start = self.take().span;
                let name = self.name()?;
                self.expect(Kind::Colon)?;
                let ty = self.type_annotation()?;
                self.expect(Kind::Eq)?;
                let value = self.required_expression()?;
                self.required_constants.pop();
                let end = self.expect(Kind::Semi)?.span;
                statics.push(StaticDeclaration {
                    name,
                    ty,
                    value,
                    span: start.through(end),
                });
                continue;
            }
            if self.at(Kind::Const) {
                if constants.len() >= crate::named_constants::MAX_DECLARATIONS {
                    return Err(self.error("constant declaration resource limit exceeded (4096)"));
                }
                let start = self.take().span;
                let name = self.name()?;
                self.expect(Kind::Colon)?;
                let ty = self.type_annotation()?;
                self.expect(Kind::Eq)?;
                let value = self.required_expression()?;
                self.required_constants.pop(); // Named initializers are evaluated in dependency order.
                let end = self.expect(Kind::Semi)?.span;
                constants.push(ConstantDeclaration {
                    name,
                    ty,
                    value,
                    span: start.through(end),
                });
                continue;
            }
            if self.at(Kind::ConstAssert) {
                self.take();
                self.expect(Kind::LParen)?;
                let value = self.required_expression()?;
                self.required_constants.pop();
                self.expect(Kind::RParen)?;
                self.expect(Kind::Semi)?;
                assertions.push(value);
                continue;
            }

            let copy = self.at(Kind::Ident)
                && &self.text[self.current().span.start..self.current().span.end] == "copy"
                && self.tokens.get(self.pos + 1).is_some_and(|t| {
                    t.kind == Kind::Struct
                        || (t.kind == Kind::Ident && &self.text[t.span.start..t.span.end] == "enum")
                });
            if copy {
                self.take();
            }
            if self.at(Kind::Ident)
                && &self.text[self.current().span.start..self.current().span.end] == "enum"
            {
                self.take();
                if structs.len() >= crate::aggregate::MAX_SUBOBJECTS {
                    return Err(self.error("nominal declaration resource limit exceeded (4096)"));
                }
                let name = self.name()?;
                self.expect(Kind::LBrace)?;
                let mut variants = Vec::new();
                let mut names = std::collections::HashSet::new();
                while !self.at(Kind::RBrace) {
                    if variants.len() >= crate::enums::MAX_VARIANTS
                        || variant_count >= crate::enums::MAX_TOTAL_VARIANTS
                    {
                        return Err(self.error("enum variant declaration resource limit exceeded"));
                    }
                    let next_count = variant_count.checked_add(1).ok_or_else(|| {
                        self.error("enum variant declaration accounting overflow")
                    })?;
                    let variant = self.name()?;
                    if !names.insert(variant.text.clone()) {
                        return Err(self.error("duplicate enum variant"));
                    }
                    let (kind, end) = if self.eat(Kind::LParen) {
                        (crate::enums::PayloadKind::Positional, Some(Kind::RParen))
                    } else if self.eat(Kind::LBrace) {
                        (crate::enums::PayloadKind::Named, Some(Kind::RBrace))
                    } else {
                        (crate::enums::PayloadKind::Fieldless, None)
                    };
                    let mut fields = Vec::new();
                    if let Some(end) = end {
                        while !self.at(end) {
                            if payload_count >= crate::enums::MAX_PAYLOAD_FIELDS {
                                return Err(self.error(
                                    "enum payload declaration resource limit exceeded (16384)",
                                ));
                            }
                            payload_count += 1;
                            let name = if kind == crate::enums::PayloadKind::Named {
                                let name = self.name()?;
                                self.expect(Kind::Colon)?;
                                name
                            } else {
                                Name {
                                    text: fields.len().to_string(),
                                    span: self.current().span,
                                }
                            };
                            let ty = self.type_annotation()?;
                            fields.push(FieldDeclaration {
                                name,
                                ty,
                                default: None,
                            });
                            if !self.eat(Kind::Comma) {
                                break;
                            }
                        }
                        self.expect(end)?;
                        if fields.is_empty() {
                            return Err(self.error("empty enum payload is unsupported"));
                        }
                    }
                    variants.push(VariantDeclaration {
                        name: variant,
                        kind,
                        fields,
                    });
                    variant_count = next_count;
                    if !self.eat(Kind::Comma) {
                        break;
                    }
                }
                self.expect(Kind::RBrace)?;
                if variants.is_empty() {
                    return Err(self.error("empty enums are unsupported"));
                }
                structs.push(Struct {
                    variants: Some(variants),
                    copy,
                    name,
                    fields: Vec::new(),
                });
            } else if self.eat(Kind::Struct) {
                let name = self.name()?;
                self.expect(Kind::LBrace)?;
                let mut fields = Vec::new();
                while !self.at(Kind::RBrace) {
                    let name = self.name()?;
                    self.expect(Kind::Colon)?;
                    let ty = self.type_annotation()?;
                    let default = if self.eat(Kind::Eq) {
                        let value = self.required_expression()?;
                        self.required_constants.pop();
                        Some(value)
                    } else {
                        None
                    };
                    fields.push(FieldDeclaration { name, ty, default });
                    if !self.eat(Kind::Comma) {
                        break;
                    }
                }
                self.expect(Kind::RBrace)?;
                structs.push(Struct {
                    variants: None,
                    copy,
                    name,
                    fields,
                });
            } else if self.at(Kind::Drop) {
                let start = self.take().span;
                let target = self.name()?;
                self.expect(Kind::LParen)?;
                let receiver = self.name()?;
                self.expect(Kind::RParen)?;
                let body = self.block()?;
                let receiver_ty = TypeAnnotation::named(target.clone());
                let result_ty = TypeAnnotation::named(Name {
                    text: "unit".into(),
                    span: start,
                });
                self.type_annotations
                    .extend([receiver_ty.clone(), result_ty.clone()]);
                functions.push(Function {
                    destructor: Some(target.clone()),
                    name: Name {
                        text: format!("$drop_{}", target.text),
                        span: target.span,
                    },
                    parameters: vec![Parameter {
                        name: receiver,
                        ty: receiver_ty,
                    }],
                    result: result_ty,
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
            statics,
            constants,
            assertions,
            functions,
            structs,
            type_annotations: self.type_annotations,
            index_candidates: self.index_candidates,
            required_constants: self.required_constants,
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
            return_field.push(self.projection(true)?);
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
        self.nesting_limit()?;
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
        if self.match_ahead() {
            let m = self.match_expression(true)?;
            return Ok(Statement {
                span: m.span,
                kind: StatementKind::Match(Box::new(m)),
            });
        }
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
                Some(self.condition_expression()?)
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
            let condition = self.condition_expression()?;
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
    fn condition_expression(&mut self) -> Result<Expr, Diagnostic> {
        self.condition = true;
        let result = self.expression(0);
        self.condition = false;
        result
    }
    fn delimited_expression(&mut self) -> Result<Expr, Diagnostic> {
        let saved = self.condition;
        self.condition = false;
        let result = self.expression(0);
        self.condition = saved;
        result
    }
    // Preserve `if flag {}` / `while flag {}`, including a following `*p = ...`.
    // Delimited operands cannot contain the statement's block; projections also
    // disambiguate the brace pair without consulting value/type namespaces.
    fn empty_constructor(&self) -> bool {
        self.tokens
            .get(self.pos + 1)
            .is_some_and(|t| t.kind == Kind::RBrace)
            && (!self.condition
                || self
                    .tokens
                    .get(self.pos + 2)
                    .is_some_and(|t| matches!(t.kind, Kind::Dot | Kind::LBracket)))
    }
    fn expression(&mut self, min: u8) -> Result<Expr, Diagnostic> {
        if self.depth == 0 {
            self.nodes = 0;
        }
        self.nodes += 1;
        if self.nodes > self.node_limit() {
            return Err(self.size_error());
        }
        // Bound syntax depth before recursive parsing, checking, debug printing or drop.
        self.nesting_limit()?;
        self.depth += 1;
        let result = self.expression_inner(min);
        self.depth -= 1;
        result
    }
    // Prefix construction frames must end before recursively parsing index operands.
    fn primary_expression(&mut self) -> Result<Expr, Diagnostic> {
        if self.match_ahead() {
            return self.match_primary();
        }
        let token = self.take();
        if token.kind == Kind::Ident {
            self.identifier_expression(token)
        } else {
            self.simple_primary(token)
        }
    }
    fn match_primary(&mut self) -> Result<Expr, Diagnostic> {
        let m = self.match_expression(false)?;
        Ok(Expr {
            span: m.span,
            kind: ExprKind::Match(Box::new(m)),
        })
    }
    fn identifier_expression(&mut self, token: Token) -> Result<Expr, Diagnostic> {
        let name = Name {
            text: self.text[token.span.start..token.span.end].into(),
            span: token.span,
        };

        if self.eat(Kind::LParen) {
            return self.call_primary(token, name);
        }
        self.named_primary(token, name)
    }
    fn call_primary(&mut self, token: Token, name: Name) -> Result<Expr, Diagnostic> {
        Ok({
            let mut arguments = Vec::new();
            if !self.at(Kind::RParen) {
                loop {
                    arguments.push(self.delimited_expression()?);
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
        })
    }
    fn named_primary(&mut self, token: Token, name: Name) -> Result<Expr, Diagnostic> {
        Ok({
            if self.at(Kind::Colon) {
                self.take();
                self.expect(Kind::Colon)?;
                let variant = self.name()?;
                let (payload, end) = self.variant_arguments(variant.span)?;
                Expr {
                    span: token.span.through(end),
                    kind: ExprKind::Variant {
                        nominal: name,
                        variant,
                        payload: Box::new(payload),
                    },
                }
            } else if self.at(Kind::Dot)
                && self
                    .tokens
                    .get(self.pos + 1)
                    .is_some_and(|t| t.kind == Kind::Ident)
                && self
                    .tokens
                    .get(self.pos + 2)
                    .is_some_and(|t| t.kind == Kind::LParen)
            {
                self.take();
                let policy_name = self.name()?;
                let policy = crate::integer::ConversionPolicy::parse(&policy_name.text)
                    .ok_or_else(|| {
                        Diagnostic::new(
                            Phase::Syntax,
                            policy_name.span,
                            "expected integer conversion policy checked, wrapping or saturating",
                        )
                    })?;
                self.expect(Kind::LParen)?;
                let operand = Box::new(self.delimited_expression()?);
                let end = self.expect(Kind::RParen)?.span;
                Expr {
                    kind: ExprKind::Convert {
                        destination: name,
                        policy,
                        operand,
                    },
                    span: token.span.through(end),
                }
            } else if self.at(Kind::LBrace)
                && (self.empty_constructor() || self.field_initializer_ahead())
            {
                self.take();
                let mut fields = Vec::new();
                while !self.at(Kind::RBrace) {
                    let field = self.name()?;
                    self.expect(Kind::Colon)?;
                    let value = self.delimited_expression()?;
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
            } else {
                Expr {
                    kind: ExprKind::Name(name),
                    span: token.span,
                }
            }
        })
    }
    fn simple_primary(&mut self, token: Token) -> Result<Expr, Diagnostic> {
        Ok(match token.kind {
            Kind::Amp | Kind::Star => {
                let mutable = token.kind == Kind::Amp && self.eat(Kind::Mut);
                let operand = self.expression(10)?;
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
            Kind::Ident => return self.identifier_expression(token),
            Kind::LBracket => {
                let mut elements = Vec::new();
                let mut repeat = None;
                while !self.at(Kind::RBracket) {
                    elements.push(self.delimited_expression()?);
                    if elements.len() == 1 && self.eat(Kind::Semi) {
                        let count = self.required_expression()?;
                        repeat = Some(ExprKind::Repeat {
                            value: Box::new(elements.remove(0)),
                            count,
                        });
                        break;
                    }
                    if !self.eat(Kind::Comma) {
                        break;
                    }
                }
                let end = self.expect(Kind::RBracket)?.span;
                Expr {
                    kind: repeat.unwrap_or(ExprKind::Array(elements)),
                    span: token.span.through(end),
                }
            }
            Kind::LParen => {
                if self.at(Kind::RParen) {
                    let end = self.take().span;
                    Expr {
                        kind: ExprKind::Unit,
                        span: token.span.through(end),
                    }
                } else {
                    let expr = self.delimited_expression()?;
                    let end = self.expect(Kind::RParen)?.span;
                    Expr {
                        kind: ExprKind::Group(Box::new(expr)),
                        span: token.span.through(end),
                    }
                }
            }
            Kind::Move => {
                let operand = self.expression(10)?;
                let span = token.span.through(operand.span);
                Expr {
                    kind: ExprKind::Move(Box::new(operand)),
                    span,
                }
            }
            Kind::Minus | Kind::Bang | Kind::Tilde => {
                let operand = self.expression(10)?;
                let span = token.span.through(operand.span);
                Expr {
                    kind: ExprKind::Unary {
                        op: if token.kind == Kind::Minus {
                            UnaryOp::Negate
                        } else if token.kind == Kind::Tilde {
                            UnaryOp::Complement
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
        })
    }
    fn match_ahead(&self) -> bool {
        if self.current().kind != Kind::Ident
            || &self.text[self.current().span.start..self.current().span.end] != "match"
        {
            return false;
        }
        if self
            .tokens
            .get(self.pos + 1)
            .is_none_or(|t| t.kind != Kind::LParen)
        {
            return self.tokens.get(self.pos + 1).is_some_and(|t| {
                matches!(t.kind, Kind::Ident | Kind::Move | Kind::Star | Kind::Amp)
            });
        }
        let mut depth = 0usize;
        for (i, t) in self.tokens.iter().enumerate().skip(self.pos + 1) {
            if t.kind == Kind::LParen {
                depth += 1;
            }
            if t.kind == Kind::RParen {
                depth -= 1;
                if depth == 0 {
                    return self.match_arm_ahead(i + 1);
                }
            }
        }
        false
    }
    fn match_arm_ahead(&self, brace: usize) -> bool {
        if self
            .tokens
            .get(brace)
            .is_none_or(|t| t.kind != Kind::LBrace)
        {
            return false;
        }
        self.tokens
            .get(brace + 1)
            .is_some_and(|t| t.kind == Kind::Ident)
            && (self
                .tokens
                .get(brace + 2)
                .is_some_and(|t| t.kind == Kind::Colon)
                || self
                    .tokens
                    .get(brace + 2)
                    .is_some_and(|t| t.kind == Kind::Eq))
    }
    fn match_expression(&mut self, statement: bool) -> Result<Match, Diagnostic> {
        let start = self.take().span;
        let scrutinee = self.condition_expression()?;
        self.expect(Kind::LBrace)?;
        let mut arms = Vec::new();
        while !self.at(Kind::RBrace) {
            if arms.len() > crate::enums::MAX_VARIANTS {
                return Err(self.error("match arm resource limit exceeded (4097)"));
            }
            let name = self.name()?;
            let arm_start = name.span;
            let pattern = if name.text == "_" {
                Pattern::Wildcard(name.span)
            } else {
                self.expect(Kind::Colon)?;
                self.expect(Kind::Colon)?;
                let variant = self.name()?;
                let bindings = if self.eat(Kind::LParen) {
                    let mut names = Vec::new();
                    while !self.at(Kind::RParen) {
                        if names.len() == crate::enums::MAX_PAYLOAD_FIELDS {
                            return Err(
                                self.error("pattern binding resource limit exceeded (16384)")
                            );
                        }
                        names.push(self.pattern_name()?);
                        if !self.eat(Kind::Comma) {
                            break;
                        }
                    }
                    self.expect(Kind::RParen)?;
                    PatternBindings::Positional(names)
                } else if self.eat(Kind::LBrace) {
                    let mut names = Vec::new();
                    while !self.at(Kind::RBrace) {
                        if names.len() == crate::enums::MAX_PAYLOAD_FIELDS {
                            return Err(
                                self.error("pattern binding resource limit exceeded (16384)")
                            );
                        }
                        let field = self.pattern_name()?;
                        let binding = if self.eat(Kind::Colon) {
                            self.pattern_name()?
                        } else {
                            field.clone()
                        };
                        names.push((field, binding));
                        if !self.eat(Kind::Comma) {
                            break;
                        }
                    }
                    self.expect(Kind::RBrace)?;
                    PatternBindings::Named(names)
                } else {
                    PatternBindings::Fieldless
                };
                Pattern::Variant {
                    nominal: name,
                    variant,
                    bindings,
                }
            };
            self.expect(Kind::Eq)?;
            self.expect(Kind::Gt)?;
            let (body, end) = if statement {
                let b = self.block()?;
                let end = b.span;
                (MatchBody::Block(b), end)
            } else {
                let e = self.delimited_expression()?;
                let end = e.span;
                (MatchBody::Expression(e), end)
            };
            arms.push(MatchArm {
                pattern,
                body,
                span: arm_start.through(end),
            });
            if !self.eat(Kind::Comma) {
                break;
            }
        }
        let end = self.expect(Kind::RBrace)?.span;
        Ok(Match {
            scrutinee,
            arms,
            span: start.through(end),
        })
    }
    fn variant_arguments(&mut self, span: Span) -> Result<(VariantArguments, Span), Diagnostic> {
        if self.eat(Kind::LParen) {
            let mut values = Vec::new();
            while !self.at(Kind::RParen) {
                values.push(self.delimited_expression()?);
                if !self.eat(Kind::Comma) {
                    break;
                }
            }
            let end = self.expect(Kind::RParen)?.span;
            Ok((VariantArguments::Positional(values), end))
        } else if self.at(Kind::LBrace) && (!self.condition || self.field_initializer_ahead()) {
            self.take();
            let mut values = Vec::new();
            while !self.at(Kind::RBrace) {
                let name = self.name()?;
                self.expect(Kind::Colon)?;
                let value = self.delimited_expression()?;
                values.push((name, value));
                if !self.eat(Kind::Comma) {
                    break;
                }
            }
            let end = self.expect(Kind::RBrace)?.span;
            Ok((VariantArguments::Named(values), end))
        } else {
            Ok((VariantArguments::Fieldless, span))
        }
    }
    fn field_initializer_ahead(&self) -> bool {
        self.tokens
            .get(self.pos + 1)
            .is_some_and(|t| t.kind == Kind::Ident)
            && self
                .tokens
                .get(self.pos + 2)
                .is_some_and(|t| t.kind == Kind::Colon)
            && self
                .tokens
                .get(self.pos + 3)
                .is_none_or(|t| t.kind != Kind::Colon)
    }
    fn expression_inner(&mut self, min: u8) -> Result<Expr, Diagnostic> {
        let mut left = self.primary_expression()?;
        self.ast_depth(&left)?;
        let mut chain = 0;
        while self.at(Kind::Dot) || self.at(Kind::LBracket) {
            chain += 1;
            self.nodes += 1;
            if chain > crate::aggregate::MAX_DEPTH {
                return Err(self.error("projection path resource limit exceeded (64)"));
            }
            if chain + self.depth >= 128 {
                return Err(self.error("expression AST depth exceeds the frontend limit (128)"));
            }
            if self.nodes > self.node_limit() {
                return Err(self.size_error());
            }
            let field = self.projection(false)?;
            let span = left.span.through(field.span);
            left = Expr {
                kind: ExprKind::Field {
                    owner: Box::new(left),
                    field,
                },
                span,
            };
            self.ast_depth(&left)?;
        }
        while let Some((op, precedence)) = binary(self.current().kind) {
            if precedence < min {
                break;
            }
            // A flat left-associated chain also creates a recursive AST.
            chain += 1;
            if chain + self.depth >= 128 {
                return Err(self.error("expression AST depth exceeds the frontend limit (128)"));
            }
            self.take();
            let right = self.expression(precedence + 1)?;
            let span = left.span.through(right.span);
            self.nodes += 1;
            if self.nodes > self.node_limit() {
                return Err(self.size_error());
            }
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
            self.ast_depth(&left)?;
        }
        self.ast_depth(&left)?;
        Ok(left)
    }
}

fn binary(kind: Kind) -> Option<(BinaryOp, u8)> {
    use BinaryOp::*;
    Some(match kind {
        Kind::OrOr => (ShortCircuitOr, 0),
        Kind::AndAnd => (ShortCircuitAnd, 1),
        Kind::Pipe => (BitOr, 2),
        Kind::Caret => (BitXor, 3),
        Kind::Amp => (BitAnd, 4),
        Kind::EqEq => (Equal, 5),
        Kind::Ne => (NotEqual, 5),
        Kind::Lt => (Less, 6),
        Kind::Le => (LessEqual, 6),
        Kind::Gt => (Greater, 6),
        Kind::Ge => (GreaterEqual, 6),
        Kind::ShiftLeft => (ShiftLeft, 7),
        Kind::ShiftRight => (ShiftRight, 7),
        Kind::Plus => (Add, 8),
        Kind::Minus => (Subtract, 8),
        Kind::Star => (Multiply, 9),
        Kind::Slash => (Divide, 9),
        Kind::Percent => (Remainder, 9),
        _ => return None,
    })
}
