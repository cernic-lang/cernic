//! Lower checked identities/types/conversions without resolving source names.
use crate::aggregate::ProjectionPath;
use crate::{
    ast,
    ir::*,
    ir_validation::ValidationError,
    semantic::{CheckedProgram, FunctionSemantics, Resolution, Type, Widening},
    source::Span,
};
use std::collections::HashMap;
#[derive(Debug)]
pub(crate) enum LoweringError {
    Invalid(ValidationError),
    Resource(crate::diagnostics::Diagnostic),
}
impl std::fmt::Display for LoweringError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(e) => e.fmt(f),
            Self::Resource(e) => f.write_str(&e.message),
        }
    }
}
impl LoweringError {
    pub(crate) fn diagnostic(self) -> crate::diagnostics::Diagnostic {
        match self {
            Self::Resource(e) => e,
            Self::Invalid(e) => crate::diagnostics::Diagnostic::new(
                crate::diagnostics::Phase::Semantic,
                Span::new(0, 0),
                format!("compiler implementation error: {e}"),
            ),
        }
    }
}
impl From<ValidationError> for LoweringError {
    fn from(e: ValidationError) -> Self {
        Self::Invalid(e)
    }
}

/// Compilation-wide generated instruction work. Transfers and in-place kind
/// replacements do not emit new instructions; cleanup reserves new emissions.
#[derive(Default)]
pub(crate) struct InstructionBudget {
    pub(crate) emitted: usize,
    pub(crate) pattern_work: usize,
}
pub(crate) const MAX_GENERATED_INSTRUCTIONS: usize = 262_144;
impl InstructionBudget {
    pub(crate) fn charge(&mut self, span: Span) -> Result<(), LoweringError> {
        crate::constant_values::charge(
            &mut self.emitted,
            1,
            MAX_GENERATED_INSTRUCTIONS,
            span,
            "generated IR instruction",
        )
        .map_err(LoweringError::Resource)
    }
}
pub fn lower(checked: &CheckedProgram) -> Result<ValidatedProgram, ValidationError> {
    let (raw, budget) = lower_raw(checked).map_err(|e| ValidationError(e.to_string()))?;
    let elaborated =
        crate::cleanup::elaborate(raw, budget).map_err(|e| ValidationError(e.to_string()))?;
    ValidatedProgram::new(elaborated)
}
pub(crate) fn lower_raw(
    checked: &CheckedProgram,
) -> Result<(Program, InstructionBudget), LoweringError> {
    let mut functions = Vec::new();
    let mut emitted = InstructionBudget::default();
    for (index, syntax) in checked.syntax.functions.iter().enumerate() {
        let info = checked
            .functions
            .get(index)
            .ok_or_else(|| bug("missing function semantics"))?;
        let signature = checked
            .signatures
            .get(index)
            .ok_or_else(|| bug("missing signature"))?;
        let mut builder = Builder {
            arena: &checked.constant_arena,
            emitted: &mut emitted,
            capabilities: &checked.capabilities,
            function: Function {
                accesses: Vec::new(),
                name: signature.name.clone(),
                parameters: signature.parameters.clone(),
                result: signature.result,
                borrowed_return: signature.borrowed_return,
                places: info
                    .locals
                    .iter()
                    .enumerate()
                    .map(|(i, local)| Place {
                        name: Some(local.name.clone()),
                        ty: local.ty,
                        mutable: local.mutable,
                        kind: if i < signature.parameters.len() {
                            if syntax.destructor.is_some() {
                                PlaceKind::Receiver
                            } else {
                                PlaceKind::Parameter(i)
                            }
                        } else {
                            PlaceKind::Local
                        },
                        scope: local.scope,
                        span: local.declaration,
                    })
                    .collect(),
                scopes: info.scopes.clone(),
                blocks: vec![BasicBlock::default()],
                entry: BlockId(0),
                span: syntax.span,
            },
            records: Records::new(info),
            current: Some(BlockId(0)),
            scope: 0,
            next_value: 0,
            loops: Vec::new(),
        };
        for (i, ty) in signature.parameters.iter().enumerate() {
            let span = syntax.parameters[i].name.span;
            if syntax.destructor.is_some() {
                builder.effect(InstructionKind::Receiver(PlaceId(i)), span)?;
                continue;
            }
            let value = builder.emit(InstructionKind::Parameter(i), *ty, span)?;
            builder.store(PlaceId(i), value, span)?;
        }
        builder.statements(&syntax.body)?;
        if builder.current.is_some() && syntax.destructor.is_some() {
            builder.terminate(TerminatorKind::Return(None), syntax.span)?;
        }
        if builder.current.is_some() {
            return Err(bug("checked function has reachable fallthrough"));
        }
        functions.push(builder.function);
    }
    Ok((
        Program {
            statics: checked.statics.clone(),
            arrays: checked.arrays.clone(),
            functions,
            structs: checked.structs.clone(),
        },
        emitted,
    ))
}
fn bug(message: &str) -> LoweringError {
    LoweringError::Invalid(ValidationError(format!("lowering: {message}")))
}
#[derive(Clone)]
struct Records {
    advanced_matches: HashMap<Span, crate::patterns::RuntimePlan>,
    matches: HashMap<Span, crate::enums::MatchPlan>,
    variants: HashMap<Span, (crate::enums::VariantId, Vec<usize>)>,
    indexed: HashMap<Span, crate::indexed::AccessPlan>,
    constructions: HashMap<Span, crate::semantic::ConstructionPlan>,
    materializations: HashMap<Span, crate::const_eval::ConstValue>,
    repetitions: HashMap<Span, usize>,
    types: HashMap<Span, Type>,
    uses: HashMap<Span, Resolution>,
    widenings: HashMap<Span, Widening>,
    declarations: HashMap<Span, PlaceId>,
    scopes: HashMap<Span, usize>,
}
impl Records {
    fn new(info: &FunctionSemantics) -> Self {
        Self {
            advanced_matches: info.advanced_matches.clone(),
            matches: info.matches.clone(),
            variants: info.variants.clone(),
            indexed: info.indexed.clone(),
            materializations: info.materializations.iter().copied().collect(),
            constructions: info.constructions.clone(),
            repetitions: info.repetitions.clone(),
            types: info.expressions.iter().map(|e| (e.span, e.ty)).collect(),
            uses: info
                .uses
                .iter()
                .map(|u| (u.span, u.target.clone()))
                .collect(),
            widenings: info.widenings.iter().map(|w| (w.span, w.clone())).collect(),
            declarations: info
                .locals
                .iter()
                .enumerate()
                .map(|(i, l)| (l.declaration, PlaceId(i)))
                .collect(),
            scopes: info
                .scopes
                .iter()
                .enumerate()
                .map(|(i, s)| (s.span, i))
                .collect(),
        }
    }
    fn ty(&self, span: Span) -> Result<Type, LoweringError> {
        self.types
            .get(&span)
            .copied()
            .ok_or_else(|| bug("missing expression type"))
    }
    fn place(&self, span: Span) -> Result<PlaceId, LoweringError> {
        match self.uses.get(&span) {
            Some(Resolution::Local(i)) => Ok(PlaceId(*i)),
            _ => Err(bug("missing resolved local")),
        }
    }
}
struct LoopContext {
    continuation: BlockId,
    scope: usize,
    exit: Option<BlockId>,
}
#[path = "advanced_lowering.rs"]
mod advanced_lowering;
#[path = "match_lowering.rs"]
mod match_lowering;
struct Builder<'a> {
    arena: &'a crate::constant_values::ValueArena,
    emitted: &'a mut InstructionBudget,
    capabilities: &'a crate::aggregate::Capabilities,
    function: Function,
    records: Records,
    current: Option<BlockId>,
    scope: usize,
    next_value: usize,
    loops: Vec<LoopContext>,
}
impl Builder<'_> {
    fn emission(&mut self, span: Span) -> Result<(), LoweringError> {
        self.emitted.charge(span)
    }
    fn materialize(
        &mut self,
        value: crate::const_eval::ConstValue,
        span: Span,
    ) -> Result<Value, LoweringError> {
        if !value.ty().is_aggregate()
            && !matches!(value, crate::const_eval::ConstValue::EnumPayload { .. })
        {
            return self.emit(
                InstructionKind::Const(value.ir_constant()),
                value.ty(),
                span,
            );
        }
        let children = self.arena.children(value).to_vec();
        let mut values = Vec::with_capacity(children.len());
        for child in children {
            values.push(self.materialize(child, span)?.id);
        }
        let kind = match value.ty() {
            Type::Struct(nominal) => InstructionKind::Construct {
                nominal,
                fields: values,
            },
            Type::Array(array) => InstructionKind::Array {
                array,
                elements: values,
            },
            Type::Enum(_) => {
                let crate::const_eval::ConstValue::EnumPayload { variant, .. } = value else {
                    return Err(bug("enum payload constant"));
                };
                InstructionKind::EnumConstruct {
                    variant,
                    fields: values,
                }
            }
            _ => return Err(bug("aggregate constant identity")),
        };
        self.emit(kind, value.ty(), span)
    }

    fn effect(&mut self, kind: InstructionKind, span: Span) -> Result<(), LoweringError> {
        self.emission(span)?;
        let block = self.current.ok_or_else(|| bug("effect after terminator"))?;
        self.function.blocks[block.0]
            .instructions
            .push(Instruction {
                result: None,
                kind,
                scope: self.scope,
                span,
            });
        Ok(())
    }
    fn leave_to(&mut self, target: usize, span: Span) -> Result<(), LoweringError> {
        while self.scope != target {
            self.effect(InstructionKind::ExitScope(self.scope), span)?;
            self.scope = self.function.scopes[self.scope]
                .parent
                .ok_or_else(|| bug("invalid scope exit"))?;
        }
        Ok(())
    }
    fn block(&mut self) -> BlockId {
        let id = BlockId(self.function.blocks.len());
        self.function.blocks.push(BasicBlock::default());
        id
    }
    fn emit(
        &mut self,
        kind: InstructionKind,
        ty: Type,
        span: Span,
    ) -> Result<Value, LoweringError> {
        self.emission(span)?;
        let block = self
            .current
            .ok_or_else(|| bug("instruction after terminator"))?;
        let value = Value {
            id: ValueId(self.next_value),
            ty,
        };
        self.next_value += 1;
        self.function.blocks[block.0]
            .instructions
            .push(Instruction {
                result: Some(value),
                kind,
                scope: self.scope,
                span,
            });
        Ok(value)
    }
    fn store(&mut self, place: PlaceId, value: Value, span: Span) -> Result<(), LoweringError> {
        self.emission(span)?;
        let block = self.current.ok_or_else(|| bug("store after terminator"))?;
        self.function.blocks[block.0]
            .instructions
            .push(Instruction {
                result: None,
                kind: InstructionKind::Store {
                    place,
                    value: value.id,
                },
                scope: self.scope,
                span,
            });
        Ok(())
    }
    fn terminate(&mut self, kind: TerminatorKind, span: Span) -> Result<(), LoweringError> {
        let block = self
            .current
            .take()
            .ok_or_else(|| bug("duplicate terminator"))?;
        self.function.blocks[block.0].terminator = Some(Terminator {
            kind,
            scope: self.scope,
            span,
        });
        Ok(())
    }
    fn internal(&mut self, ty: Type, span: Span) -> PlaceId {
        let id = PlaceId(self.function.places.len());
        self.function.places.push(Place {
            name: None,
            ty,
            mutable: true,
            kind: PlaceKind::Internal,
            scope: self.scope,
            span,
        });
        id
    }
    fn save(&mut self, value: Value, span: Span) -> Result<PlaceId, LoweringError> {
        let place = self.internal(value.ty, span);
        self.store(place, value, span)?;
        Ok(place)
    }
    fn load(&mut self, place: PlaceId, span: Span) -> Result<Value, LoweringError> {
        let ty = self
            .function
            .places
            .get(place.0)
            .ok_or_else(|| bug("invalid checked place"))?
            .ty;
        self.emit(
            if !self.capabilities.get(ty).copy {
                InstructionKind::Move(place)
            } else {
                InstructionKind::Load(place)
            },
            ty,
            span,
        )
    }
    fn statements(&mut self, statements: &[ast::Statement]) -> Result<(), LoweringError> {
        for statement in statements {
            if self.current.is_none() {
                break;
            } // Already semantically checked.
            self.statement(statement)?;
        }
        Ok(())
    }
    fn enter_scope(&mut self, span: Span) -> Result<(), LoweringError> {
        self.effect(InstructionKind::EnterScope(self.scope), span)
    }
    fn lexical_block(&mut self, block: &ast::Block) -> Result<(), LoweringError> {
        let parent = self.scope;
        self.scope = *self
            .records
            .scopes
            .get(&block.span)
            .ok_or_else(|| bug("missing lexical scope"))?;
        self.enter_scope(block.span)?;
        self.statements(&block.statements)?;
        if self.current.is_some() {
            self.leave_to(parent, block.span)?;
        }
        self.scope = parent;
        Ok(())
    }
    fn statement(&mut self, statement: &ast::Statement) -> Result<(), LoweringError> {
        match &statement.kind {
            ast::StatementKind::Match(m) => {
                self.lower_match(m, None)?;
                Ok(())
            }
            ast::StatementKind::Block(block) => self.lexical_block(block),
            ast::StatementKind::While { .. }
            | ast::StatementKind::Loop(_)
            | ast::StatementKind::Break
            | ast::StatementKind::Continue
            | ast::StatementKind::If { .. } => self.control_statement(statement),
            _ => self.value_statement(statement),
        }
    }
    fn value_statement(&mut self, statement: &ast::Statement) -> Result<(), LoweringError> {
        match &statement.kind {
            ast::StatementKind::Binding { name, value, .. } => {
                let place = *self
                    .records
                    .declarations
                    .get(&name.span)
                    .ok_or_else(|| bug("missing declaration identity"))?;
                let value = value
                    .as_ref()
                    .map(|value| self.expression(value))
                    .transpose()?;
                self.effect(InstructionKind::Declare(place), name.span)?;
                if let Some(value) = value {
                    self.store(place, value, name.span)?;
                }
                self.effect(InstructionKind::EndExpression, statement.span)?;
            }
            ast::StatementKind::Assign { name, value } => {
                let place = self.records.place(name.span)?;
                self.effect(InstructionKind::Protect(place), name.span)?;
                let value = self.expression(value)?;
                self.store(place, value, name.span)?;
                self.effect(InstructionKind::EndExpression, statement.span)?;
            }
            ast::StatementKind::Call(expr) => {
                let value = self.expression(expr)?;
                if value.ty.is_aggregate() || matches!(value.ty, Type::Enum(_)) {
                    let place = self.save(value, expr.span)?;
                    self.effect(InstructionKind::Destroy(place), expr.span)?;
                }
                self.effect(InstructionKind::EndExpression, statement.span)?;
            }
            ast::StatementKind::Write { target, value } => {
                if self
                    .records
                    .indexed
                    .contains_key(&crate::semantic::ungroup(target).span)
                {
                    let access = self.indexed_access(target)?;
                    self.effect(InstructionKind::ProtectIndexed(access), target.span)?;
                    let value = self.expression(value)?;
                    self.effect(
                        InstructionKind::WriteIndexed {
                            access,
                            value: value.id,
                        },
                        statement.span,
                    )?;
                    self.effect(InstructionKind::EndExpression, statement.span)?;
                    return Ok(());
                }
                let (reference, field) = match &crate::semantic::ungroup(target).kind {
                    ast::ExprKind::Deref(reference) => {
                        (self.records.place(reference.span)?, ProjectionPath::EMPTY)
                    }
                    ast::ExprKind::Field { owner, field } => {
                        let Some(Resolution::Field(_, index)) = self.records.uses.get(&field.span)
                        else {
                            return Err(bug("field resolution"));
                        };
                        (self.records.place(owner.span)?, **index)
                    }
                    _ => return Err(bug("borrowed assignment target")),
                };
                let borrowed = self.function.places[reference.0].ty.referent().is_some();
                let protection = if borrowed {
                    if field.is_empty() {
                        InstructionKind::ProtectRef(reference)
                    } else {
                        InstructionKind::ProtectRefField { reference, field }
                    }
                } else {
                    InstructionKind::ProtectField {
                        place: reference,
                        field,
                    }
                };
                self.effect(protection, target.span)?;
                let value = self.expression(value)?;
                let write = if borrowed {
                    InstructionKind::WriteRef {
                        reference,
                        field,
                        value: value.id,
                    }
                } else {
                    InstructionKind::WriteField {
                        owner: reference,
                        field,
                        value: value.id,
                    }
                };
                self.effect(write, statement.span)?;
                self.effect(InstructionKind::EndExpression, statement.span)?;
            }
            ast::StatementKind::Drop(expr) => {
                self.effect(
                    InstructionKind::Destroy(self.records.place(expr.span)?),
                    statement.span,
                )?;
            }
            ast::StatementKind::Return(expr) => {
                let value = expr.as_ref().map(|e| self.expression(e)).transpose()?;
                let scope = self.scope;
                self.leave_to(0, statement.span)?;
                self.terminate(TerminatorKind::Return(value.map(|v| v.id)), statement.span)?;
                self.scope = scope;
            }
            _ => unreachable!("dispatched statement"),
        }
        Ok(())
    }
    fn control_statement(&mut self, statement: &ast::Statement) -> Result<(), LoweringError> {
        match &statement.kind {
            ast::StatementKind::While { condition, body } => {
                let header = self.block();
                self.terminate(TerminatorKind::Jump(header), statement.span)?;
                self.current = Some(header);
                let value = self.expression(condition)?;
                let body_entry = self.block();
                let exit = self.block();
                self.terminate(
                    TerminatorKind::Branch {
                        condition: value.id,
                        then_block: body_entry,
                        else_block: exit,
                    },
                    condition.span,
                )?;
                self.loops.push(LoopContext {
                    continuation: header,
                    scope: self.scope,
                    exit: Some(exit),
                });
                self.current = Some(body_entry);
                self.lexical_block(body)?;
                if self.current.is_some() {
                    self.terminate(TerminatorKind::Jump(header), body.span)?;
                }
                self.loops.pop();
                self.current = Some(exit);
            }
            ast::StatementKind::Loop(body) => {
                let header = self.block();
                self.terminate(TerminatorKind::Jump(header), statement.span)?;
                self.loops.push(LoopContext {
                    continuation: header,
                    scope: self.scope,
                    exit: None,
                });
                self.current = Some(header);
                self.lexical_block(body)?;
                if self.current.is_some() {
                    self.terminate(TerminatorKind::Jump(header), body.span)?;
                }
                self.current = self
                    .loops
                    .pop()
                    .ok_or_else(|| bug("missing loop context"))?
                    .exit;
            }
            ast::StatementKind::Break | ast::StatementKind::Continue => {
                let context = self
                    .loops
                    .last()
                    .ok_or_else(|| bug("missing loop target"))?;
                let exit_scope = context.scope;
                let target = if matches!(statement.kind, ast::StatementKind::Continue) {
                    context.continuation
                } else if let Some(exit) = context.exit {
                    exit
                } else {
                    // Allocate only when a reachable break actually needs an exit.
                    let exit = self.block();
                    self.loops.last_mut().expect("loop context exists").exit = Some(exit);
                    exit
                };
                let scope = self.scope;
                self.leave_to(exit_scope, statement.span)?;
                self.terminate(TerminatorKind::Jump(target), statement.span)?;
                self.scope = scope;
            }
            ast::StatementKind::If {
                condition,
                then_block,
                otherwise,
            } => {
                let condition_value = self.expression(condition)?;
                let yes = self.block();
                let no = self.block();
                self.terminate(
                    TerminatorKind::Branch {
                        condition: condition_value.id,
                        then_block: yes,
                        else_block: no,
                    },
                    condition.span,
                )?;
                self.current = Some(yes);
                self.lexical_block(then_block)?;
                let yes_exit = self.current;
                self.current = Some(no);
                if let Some(otherwise) = otherwise {
                    self.statement(otherwise)?;
                }
                let no_exit = self.current;
                self.current = None;
                if yes_exit.is_some() || no_exit.is_some() {
                    let join = self.block();
                    for end in [yes_exit, no_exit].into_iter().flatten() {
                        self.current = Some(end);
                        self.terminate(TerminatorKind::Jump(join), statement.span)?;
                    }
                    self.current = Some(join);
                }
            }
            _ => unreachable!("dispatched statement"),
        }
        Ok(())
    }
    // Recursive cases have dedicated small frames. In particular, do not put
    // them in the same match as place operations: InstructionKind and inline
    // ProjectionPath temporaries otherwise accumulate in every debug frame.
    fn expression(&mut self, expr: &ast::Expr) -> Result<Value, LoweringError> {
        let ty = self.records.ty(expr.span)?;
        let value = if let Some(value) = self.records.materializations.get(&expr.span).copied() {
            if value.ty() != ty {
                return Err(bug("checked materialization type"));
            }
            self.materialize(value, expr.span)
        } else {
            match &expr.kind {
                ast::ExprKind::Match(m) => self
                    .lower_match(m, Some(ty))?
                    .ok_or_else(|| bug("match result")),
                ast::ExprKind::Variant { .. } => self.variant_expression(expr),
                ast::ExprKind::Field { .. } if self.records.indexed.contains_key(&expr.span) => {
                    self.indexed_read(expr, ty)
                }
                ast::ExprKind::Group(inner) => self.expression(inner),
                ast::ExprKind::Unary { .. } => self.unary_expression(expr, ty),
                ast::ExprKind::Binary {
                    op: ast::BinaryOp::ShortCircuitAnd,
                    left,
                    right,
                } => self.short_circuit(left, right, false, expr.span),
                ast::ExprKind::Binary {
                    op: ast::BinaryOp::ShortCircuitOr,
                    left,
                    right,
                } => self.short_circuit(left, right, true, expr.span),
                ast::ExprKind::Binary { .. } => self.binary_expression(expr, ty),
                ast::ExprKind::Convert { .. } => self.conversion_expression(expr, ty),
                ast::ExprKind::Call { .. } => self.call_expression(expr, ty),
                ast::ExprKind::Array(_) => self.array_expression(expr, ty),
                ast::ExprKind::Construct { .. } => self.construct_expression(expr, ty),
                ast::ExprKind::Repeat { .. } => self.repetition(expr, ty),
                _ => self.primary_expression(expr, ty),
            }
        }?;
        self.widen_expression(expr, value)
    }
    fn conversion_expression(
        &mut self,
        expr: &ast::Expr,
        ty: Type,
    ) -> Result<Value, LoweringError> {
        let ast::ExprKind::Convert {
            operand, policy, ..
        } = &expr.kind
        else {
            unreachable!()
        };
        let value = self.expression(operand)?;
        self.emit(
            InstructionKind::Convert {
                value: value.id,
                destination: ty,
                policy: *policy,
            },
            ty,
            expr.span,
        )
    }
    fn widen_expression(&mut self, expr: &ast::Expr, value: Value) -> Result<Value, LoweringError> {
        if let Some(widening) = self.records.widenings.get(&expr.span).cloned() {
            if value.ty != widening.from {
                return Err(bug("widening record disagrees with expression type"));
            }
            self.emit(InstructionKind::Widen(value.id), widening.to, expr.span)
        } else {
            Ok(value)
        }
    }
    fn variant_expression(&mut self, expr: &ast::Expr) -> Result<Value, LoweringError> {
        let (variant, order) = self
            .records
            .variants
            .get(&expr.span)
            .ok_or_else(|| bug("variant plan"))?
            .clone();
        let mut saved = Vec::new();
        for (index, value) in order.into_iter().zip(expr.children()) {
            let result = self.expression(value)?;
            saved.push((index, self.save(result, value.span)?, value.span));
        }
        saved.sort_by_key(|(i, _, _)| *i);
        let mut fields = Vec::new();
        for (_, place, span) in saved {
            fields.push(self.load(place, span)?.id);
        }
        let kind = if fields.is_empty() {
            InstructionKind::Const(Constant::Enum(variant))
        } else {
            InstructionKind::EnumConstruct { variant, fields }
        };
        self.emit(kind, Type::Enum(variant.nominal), expr.span)
    }
    fn unary_expression(&mut self, expr: &ast::Expr, ty: Type) -> Result<Value, LoweringError> {
        Ok(match &expr.kind {
            ast::ExprKind::Unary { op, operand } => {
                if let (ast::UnaryOp::Negate, ast::ExprKind::Integer(digits)) = (op, &operand.kind)
                {
                    // Literal sign resolution, not arithmetic constant folding.
                    // u64-sized magnitudes fit i128, including both signed minima.
                    let magnitude = i128::from(
                        crate::integer::literal_magnitude(digits)
                            .map_err(|_| bug("invalid checked signed literal"))?,
                    );
                    self.emit(
                        InstructionKind::Const(Constant::Integer(-magnitude)),
                        ty,
                        expr.span,
                    )?
                } else {
                    let value = self.expression(operand)?;
                    let op = match op {
                        ast::UnaryOp::Negate => UnaryOp::Neg,
                        ast::UnaryOp::Not => UnaryOp::Not,
                        ast::UnaryOp::Complement => UnaryOp::Complement,
                    };
                    self.emit(
                        InstructionKind::Unary {
                            op,
                            value: value.id,
                        },
                        ty,
                        expr.span,
                    )?
                }
            }

            _ => unreachable!("dispatched expression"),
        })
    }
    fn emit_binary(
        &mut self,
        op: BinaryOp,
        left: ValueId,
        right: ValueId,
        ty: Type,
        span: Span,
    ) -> Result<Value, LoweringError> {
        self.emit(InstructionKind::Binary { op, left, right }, ty, span)
    }
    fn binary_expression(&mut self, expr: &ast::Expr, ty: Type) -> Result<Value, LoweringError> {
        Ok(match &expr.kind {
            ast::ExprKind::Binary { op, left, right } => {
                let enum_comparison = matches!(self.records.ty(left.span)?, Type::Enum(_));
                let left_value = if enum_comparison {
                    self.enum_observation(left)?
                } else {
                    self.expression(left)?
                };
                // Save before the next operand: it may introduce blocks. This
                // also preserves the pre-RHS value if a future call mutates data.
                let saved = self.save(left_value, left.span)?;
                let right_value = if enum_comparison {
                    self.enum_observation(right)?
                } else {
                    self.expression(right)?
                };
                let left_value = self.load(saved, left.span)?;
                self.emit_binary(binary(*op)?, left_value.id, right_value.id, ty, expr.span)?
            }

            _ => unreachable!("dispatched expression"),
        })
    }
    fn enum_observation(&mut self, expression: &ast::Expr) -> Result<Value, LoweringError> {
        let expr = crate::semantic::ungroup(expression);
        let Type::Enum(nominal) = self.records.ty(expr.span)? else {
            return Err(bug("enum observation type"));
        };
        let source = self.enum_source(expr)?;
        self.emit(
            InstructionKind::EnumObserve(Box::new(source)),
            Type::EnumObservation(nominal),
            expr.span,
        )
    }
    fn enum_source(
        &mut self,
        expression: &ast::Expr,
    ) -> Result<crate::enums::ObservationSource, LoweringError> {
        use crate::enums::ObservationSource as S;
        let expr = crate::semantic::ungroup(expression);
        let source = if self.records.materializations.contains_key(&expr.span) {
            S::Value(self.expression(expr)?.id)
        } else {
            match &expr.kind {
                ast::ExprKind::Name(name) => S::Place {
                    place: self.records.place(name.span)?,
                    field: ProjectionPath::EMPTY,
                },
                ast::ExprKind::Deref(reference) => S::Reference {
                    reference: self.records.place(reference.span)?,
                    field: ProjectionPath::EMPTY,
                },
                ast::ExprKind::Field { .. } if self.records.indexed.contains_key(&expr.span) => {
                    S::Indexed(self.indexed_access(expr)?)
                }
                ast::ExprKind::Field { owner, field } => {
                    let place = self.records.place(owner.span)?;
                    let Some(Resolution::Field(_, field)) = self.records.uses.get(&field.span)
                    else {
                        return Err(bug("enum projection"));
                    };
                    if self.function.places[place.0].ty.referent().is_some() {
                        S::Reference {
                            reference: place,
                            field: **field,
                        }
                    } else {
                        S::Place {
                            place,
                            field: **field,
                        }
                    }
                }
                _ => S::Value(self.expression(expr)?.id),
            }
        };
        Ok(source)
    }
    fn repetition(&mut self, expr: &ast::Expr, ty: Type) -> Result<Value, LoweringError> {
        Ok(match &expr.kind {
            ast::ExprKind::Repeat { value, .. } => {
                let Type::Array(array) = ty else {
                    return Err(bug("repetition type"));
                };
                let count = self.records.repetitions[&expr.span];
                let mut elements = Vec::with_capacity(count);
                if count == 0 {
                    // A statically analyzed arm has no path back to the continuation.
                    // The literal false guard guarantees no executed initializer effects;
                    // the existing ownership/loan analyses still validate its input state.
                    let validation = self.block();
                    let continuation = self.block();
                    let sink = self.block();
                    let guard = self.emit(
                        InstructionKind::Const(Constant::Boolean(false)),
                        Type::Bool,
                        expr.span,
                    )?;
                    self.terminate(
                        TerminatorKind::Branch {
                            condition: guard.id,
                            then_block: validation,
                            else_block: continuation,
                        },
                        expr.span,
                    )?;
                    self.current = Some(validation);
                    let value = self.expression(value)?;
                    self.save(value, expr.span)?;
                    self.terminate(TerminatorKind::Jump(sink), expr.span)?;
                    self.current = Some(sink);
                    self.terminate(TerminatorKind::Jump(sink), expr.span)?;
                    self.current = Some(continuation);
                } else {
                    let first = self.expression(value)?;
                    let saved = self.save(first, expr.span)?;
                    for _ in 0..count {
                        elements.push(self.load(saved, expr.span)?.id);
                    }
                }
                self.emit(InstructionKind::Array { array, elements }, ty, expr.span)?
            }

            _ => unreachable!("dispatched expression"),
        })
    }
    fn array_expression(&mut self, expr: &ast::Expr, ty: Type) -> Result<Value, LoweringError> {
        Ok(match &expr.kind {
            ast::ExprKind::Array(elements) => {
                let Type::Array(array) = ty else {
                    return Err(bug("array literal type"));
                };
                let mut saved = Vec::new();
                for expr in elements {
                    let value = self.expression(expr)?;
                    saved.push((self.save(value, expr.span)?, expr.span));
                }
                let mut values = Vec::new();
                for (place, span) in saved {
                    values.push(self.load(place, span)?.id);
                }
                self.emit(
                    InstructionKind::Array {
                        array,
                        elements: values,
                    },
                    ty,
                    expr.span,
                )?
            }
            _ => unreachable!("dispatched expression"),
        })
    }
    fn construct_expression(&mut self, expr: &ast::Expr, ty: Type) -> Result<Value, LoweringError> {
        Ok(match &expr.kind {
            ast::ExprKind::Construct { fields, .. } => {
                let Type::Struct(nominal) = ty else {
                    return Err(bug("constructor type"));
                };
                let mut saved = Vec::new();
                let plan = self
                    .records
                    .constructions
                    .get(&expr.span)
                    .ok_or_else(|| bug("construction plan"))?
                    .clone();
                if plan.nominal != nominal {
                    return Err(bug("construction plan type"));
                }
                for (index, initializer) in plan.fields {
                    let (value, span) = match initializer {
                        crate::semantic::FieldInitializer::Explicit(written) => {
                            let e = &fields[written].1;
                            (self.expression(e)?, e.span)
                        }
                        crate::semantic::FieldInitializer::Default(value) => {
                            (self.materialize(value, expr.span)?, expr.span)
                        }
                    };
                    saved.push((index, self.save(value, span)?, span));
                }
                saved.sort_by_key(|(index, _, _)| *index);
                let fields = saved
                    .into_iter()
                    .map(|(_, p, span)| self.load(p, span).map(|v| v.id))
                    .collect::<Result<Vec<_>, _>>()?;
                self.emit(
                    InstructionKind::Construct { nominal, fields },
                    ty,
                    expr.span,
                )?
            }
            _ => unreachable!("dispatched expression"),
        })
    }
    fn call_expression(&mut self, expr: &ast::Expr, ty: Type) -> Result<Value, LoweringError> {
        Ok(match &expr.kind {
            ast::ExprKind::Call { name, arguments } => {
                let function = match self.records.uses.get(&name.span) {
                    Some(Resolution::Function(i)) => FunctionId(*i),
                    _ => return Err(bug("missing resolved function")),
                };
                let mut saved = Vec::new();
                for arg in arguments {
                    let value = self.expression(arg)?;
                    saved.push((self.save(value, arg.span)?, arg.span));
                }
                let mut arguments = Vec::new();
                for (place, span) in saved {
                    arguments.push(self.load(place, span)?.id);
                }
                self.emit(
                    InstructionKind::Call {
                        function,
                        arguments,
                    },
                    ty,
                    expr.span,
                )?
            }
            _ => unreachable!("dispatched expression"),
        })
    }
    fn indexed_read(&mut self, expr: &ast::Expr, ty: Type) -> Result<Value, LoweringError> {
        let access = self.indexed_access(expr)?;
        self.emit(InstructionKind::ReadIndexed(access), ty, expr.span)
    }
    fn indexed_access(
        &mut self,
        expr: &ast::Expr,
    ) -> Result<crate::indexed::AccessId, LoweringError> {
        let plan = self
            .records
            .indexed
            .get(&crate::semantic::ungroup(expr).span)
            .cloned()
            .ok_or_else(|| bug("missing indexed plan"))?;
        let id = crate::indexed::AccessId(self.function.accesses.len());
        let mut projections = Vec::new();
        let mut base = crate::semantic::ungroup(expr);
        while let ast::ExprKind::Field { owner, field } = &base.kind {
            projections.push(field);
            base = crate::semantic::ungroup(owner);
        }
        let dynamic: Vec<_> = projections
            .into_iter()
            .rev()
            .zip(plan.path.iter())
            .filter_map(|(p, step)| {
                if matches!(step, crate::indexed::Step::Runtime)
                    && let ast::ProjectionKind::Index(e) = &p.kind
                {
                    Some(e.as_ref())
                } else {
                    None
                }
            })
            .collect();
        self.effect(InstructionKind::BeginIndexed(id), expr.span)?;
        self.function.accesses.push(plan);
        for (step, index) in dynamic.into_iter().enumerate() {
            let value = self.expression(index)?;
            self.effect(
                InstructionKind::CheckIndex {
                    access: id,
                    step,
                    value: value.id,
                },
                index.span,
            )?;
        }
        Ok(id)
    }
    fn primary_expression(&mut self, expr: &ast::Expr, ty: Type) -> Result<Value, LoweringError> {
        Ok(match &expr.kind {
            ast::ExprKind::Unit => self.emit(
                InstructionKind::Const(Constant::Unit),
                Type::Unit,
                expr.span,
            )?,
            ast::ExprKind::Borrow { mutable, operand } => {
                if let Some(Resolution::StaticField(storage, field)) =
                    self.records.uses.get(&operand.span)
                {
                    return self.emit(
                        InstructionKind::StaticRef {
                            storage: *storage,
                            field: **field,
                        },
                        ty,
                        expr.span,
                    );
                }
                let kind = if let ast::ExprKind::Field { owner, field } =
                    &crate::semantic::ungroup(operand).kind
                {
                    let parent = self.records.place(owner.span)?;
                    let Some(Resolution::Field(_, index)) = self.records.uses.get(&field.span)
                    else {
                        return Err(bug("field borrow resolution"));
                    };
                    if self.function.places[parent.0].ty.referent().is_some() {
                        InstructionKind::Reborrow {
                            parent,
                            field: **index,
                            mutable: *mutable,
                        }
                    } else {
                        InstructionKind::Borrow {
                            place: parent,
                            field: **index,
                            mutable: *mutable,
                        }
                    }
                } else if let ast::ExprKind::Deref(parent) = &crate::semantic::ungroup(operand).kind
                {
                    InstructionKind::Reborrow {
                        field: ProjectionPath::EMPTY,
                        parent: self.records.place(parent.span)?,
                        mutable: *mutable,
                    }
                } else {
                    InstructionKind::Borrow {
                        field: ProjectionPath::EMPTY,
                        place: self.records.place(operand.span)?,
                        mutable: *mutable,
                    }
                };
                self.emit(kind, ty, expr.span)?
            }
            ast::ExprKind::Deref(reference) => self.emit(
                InstructionKind::ReadRef {
                    reference: self.records.place(reference.span)?,
                    field: ProjectionPath::EMPTY,
                },
                ty,
                expr.span,
            )?,
            ast::ExprKind::Move(operand) => self.emit(
                InstructionKind::Move(self.records.place(operand.span)?),
                ty,
                expr.span,
            )?,
            ast::ExprKind::Field { owner, field } => {
                if let Some(Resolution::Length(local)) = self.records.uses.get(&expr.span) {
                    return self.emit(InstructionKind::Length(PlaceId(*local)), ty, expr.span);
                }
                let owner = self.records.place(owner.span)?;
                let Some(Resolution::Field(_, field)) = self.records.uses.get(&field.span) else {
                    return Err(bug("field resolution"));
                };
                let kind = if self.function.places[owner.0].ty.referent().is_some() {
                    InstructionKind::ReadRef {
                        reference: owner,
                        field: **field,
                    }
                } else {
                    InstructionKind::Field {
                        owner,
                        field: **field,
                    }
                };
                self.emit(kind, ty, expr.span)?
            }
            ast::ExprKind::Integer(digits) => {
                let n = i128::from(
                    crate::integer::literal_magnitude(digits)
                        .map_err(|_| bug("invalid checked integer literal"))?,
                );
                self.emit(InstructionKind::Const(Constant::Integer(n)), ty, expr.span)?
            }
            ast::ExprKind::Boolean(b) => {
                self.emit(InstructionKind::Const(Constant::Boolean(*b)), ty, expr.span)?
            }
            ast::ExprKind::Name(name) => self.load(self.records.place(name.span)?, expr.span)?,
            _ => unreachable!("dispatched expression"),
        })
    }
    fn short_circuit(
        &mut self,
        left: &ast::Expr,
        right: &ast::Expr,
        skip_value: bool,
        span: Span,
    ) -> Result<Value, LoweringError> {
        let left_value = self.expression(left)?;
        let result = self.internal(Type::Bool, span);
        let rhs = self.block();
        let skipped = self.block();
        let join = self.block();
        let (then_block, else_block) = if skip_value {
            (skipped, rhs)
        } else {
            (rhs, skipped)
        };
        self.terminate(
            TerminatorKind::Branch {
                condition: left_value.id,
                then_block,
                else_block,
            },
            left.span,
        )?;
        self.current = Some(rhs);
        let right_value = self.expression(right)?;
        self.store(result, right_value, right.span)?;
        self.terminate(TerminatorKind::Jump(join), span)?;
        self.finish_short_circuit(result, skipped, join, skip_value, span)
    }
    fn finish_short_circuit(
        &mut self,
        result: PlaceId,
        skipped: BlockId,
        join: BlockId,
        skip_value: bool,
        span: Span,
    ) -> Result<Value, LoweringError> {
        self.current = Some(skipped);
        let skipped_value = self.emit(
            InstructionKind::Const(Constant::Boolean(skip_value)),
            Type::Bool,
            span,
        )?;
        self.store(result, skipped_value, span)?;
        self.terminate(TerminatorKind::Jump(join), span)?;
        self.current = Some(join);
        self.load(result, span)
    }
}
fn binary(op: ast::BinaryOp) -> Result<BinaryOp, LoweringError> {
    Ok(match op {
        ast::BinaryOp::ShiftLeft => BinaryOp::ShiftLeft,
        ast::BinaryOp::ShiftRight => BinaryOp::ShiftRight,
        ast::BinaryOp::BitAnd => BinaryOp::BitAnd,
        ast::BinaryOp::BitOr => BinaryOp::BitOr,
        ast::BinaryOp::BitXor => BinaryOp::BitXor,
        ast::BinaryOp::Add => BinaryOp::Add,
        ast::BinaryOp::Subtract => BinaryOp::Sub,
        ast::BinaryOp::Multiply => BinaryOp::Mul,
        ast::BinaryOp::Divide => BinaryOp::Div,
        ast::BinaryOp::Remainder => BinaryOp::Rem,
        ast::BinaryOp::Equal => BinaryOp::Eq,
        ast::BinaryOp::NotEqual => BinaryOp::Ne,
        ast::BinaryOp::Less => BinaryOp::Lt,
        ast::BinaryOp::LessEqual => BinaryOp::Le,
        ast::BinaryOp::Greater => BinaryOp::Gt,
        ast::BinaryOp::GreaterEqual => BinaryOp::Ge,
        _ => return Err(bug("short-circuit operator cannot be an eager instruction")),
    })
}

#[cfg(test)]
mod integer_budget_tests {
    use super::*;
    #[test]
    fn enum_observations_and_constructions_share_raw_and_cleanup_instruction_charges() {
        let text = "enum E{A}fn f()->bool{let e:E=E::A;return e==E::A;}fn g()->unit{let z:[bool;0]=[E::A==E::A;0];return;}";
        let checked = crate::semantic::check(crate::parser::parse(text).unwrap()).unwrap();
        let (program, budget) = lower_raw(&checked).unwrap();
        let instructions: Vec<_> = program
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.instructions)
            .collect();
        assert_eq!(
            instructions
                .iter()
                .filter(|i| matches!(i.kind, InstructionKind::EnumObserve(_)))
                .count(),
            4
        );
        assert_eq!(budget.emitted, instructions.len());
        let p = lower(&checked).unwrap();
        assert!(
            p.program()
                .functions
                .iter()
                .flat_map(|f| &f.blocks)
                .map(|b| b.instructions.len())
                .sum::<usize>()
                <= MAX_GENERATED_INSTRUCTIONS
        );
    }
    #[test]
    fn shifts_share_instruction_charges_in_executed_and_validation_paths() {
        let text = "fn f(a:i8,n:u64)->i8{return a<<n;}fn take(a:[i32;0])->i32{return 42;}fn g()->i32{return take([1>>32;0]);}";
        let checked = crate::semantic::check(crate::parser::parse(text).unwrap()).unwrap();
        let (program, budget) = lower_raw(&checked).unwrap();
        let instructions: Vec<_> = program
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.instructions)
            .collect();
        assert_eq!(
            instructions
                .iter()
                .filter(|i| matches!(
                    i.kind,
                    InstructionKind::Binary {
                        op: BinaryOp::ShiftLeft | BinaryOp::ShiftRight,
                        ..
                    }
                ))
                .count(),
            2
        );
        assert_eq!(budget.emitted, instructions.len());
    }
    #[test]
    fn conversions_charge_the_shared_instruction_budget_including_validation_arms() {
        let text = "fn f()->i32{return i32.checked(u8.wrapping(298));}fn take(a:[u8;0])->i32{return 42;}fn g()->i32{return take([u8.saturating(300);0]);}";
        let checked = crate::semantic::check(crate::parser::parse(text).unwrap()).unwrap();
        let (program, budget) = lower_raw(&checked).unwrap();
        let instructions: Vec<_> = program
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.instructions)
            .collect();
        assert_eq!(
            instructions
                .iter()
                .filter(|i| matches!(i.kind, InstructionKind::Convert { .. }))
                .count(),
            3
        );
        assert_eq!(budget.emitted, instructions.len());
        let mut budget = InstructionBudget {
            emitted: MAX_GENERATED_INSTRUCTIONS - 1,
            ..InstructionBudget::default()
        };
        budget.charge(Span::new(0, 0)).unwrap();
        assert!(budget.charge(Span::new(0, 0)).is_err());
        assert_eq!(budget.emitted, MAX_GENERATED_INSTRUCTIONS);
        budget.emitted = usize::MAX;
        assert!(budget.charge(Span::new(0, 0)).is_err());
        assert_eq!(budget.emitted, usize::MAX);
    }
}
