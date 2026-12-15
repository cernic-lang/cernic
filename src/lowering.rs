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

pub fn lower(checked: &CheckedProgram) -> Result<ValidatedProgram, ValidationError> {
    ValidatedProgram::new(crate::cleanup::elaborate(lower_raw(checked)?)?)
}
pub(crate) fn lower_raw(checked: &CheckedProgram) -> Result<Program, ValidationError> {
    let mut functions = Vec::new();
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
            constants: &checked.constants,
            capabilities: &checked.capabilities,
            function: Function {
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
    Ok(Program {
        arrays: checked.arrays.clone(),
        functions,
        structs: checked.structs.clone(),
    })
}
fn bug(message: &str) -> ValidationError {
    ValidationError(format!("lowering: {message}"))
}
struct Records {
    types: HashMap<Span, Type>,
    uses: HashMap<Span, Resolution>,
    widenings: HashMap<Span, Widening>,
    declarations: HashMap<Span, PlaceId>,
    scopes: HashMap<Span, usize>,
}
impl Records {
    fn new(info: &FunctionSemantics) -> Self {
        Self {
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
    fn ty(&self, span: Span) -> Result<Type, ValidationError> {
        self.types
            .get(&span)
            .copied()
            .ok_or_else(|| bug("missing expression type"))
    }
    fn place(&self, span: Span) -> Result<PlaceId, ValidationError> {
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
struct Builder<'a> {
    constants: &'a [crate::named_constants::NamedConstant],
    capabilities: &'a crate::aggregate::Capabilities,
    function: Function,
    records: Records,
    current: Option<BlockId>,
    scope: usize,
    next_value: usize,
    loops: Vec<LoopContext>,
}
impl Builder<'_> {
    fn effect(&mut self, kind: InstructionKind, span: Span) -> Result<(), ValidationError> {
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
    fn leave_to(&mut self, target: usize, span: Span) -> Result<(), ValidationError> {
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
    ) -> Result<Value, ValidationError> {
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
    fn store(&mut self, place: PlaceId, value: Value, span: Span) -> Result<(), ValidationError> {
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
    fn terminate(&mut self, kind: TerminatorKind, span: Span) -> Result<(), ValidationError> {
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
    fn save(&mut self, value: Value, span: Span) -> Result<PlaceId, ValidationError> {
        let place = self.internal(value.ty, span);
        self.store(place, value, span)?;
        Ok(place)
    }
    fn load(&mut self, place: PlaceId, span: Span) -> Result<Value, ValidationError> {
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
    fn statements(&mut self, statements: &[ast::Statement]) -> Result<(), ValidationError> {
        for statement in statements {
            if self.current.is_none() {
                break;
            } // Already semantically checked.
            self.statement(statement)?;
        }
        Ok(())
    }
    fn lexical_block(&mut self, block: &ast::Block) -> Result<(), ValidationError> {
        let parent = self.scope;
        self.scope = *self
            .records
            .scopes
            .get(&block.span)
            .ok_or_else(|| bug("missing lexical scope"))?;
        let current = self
            .current
            .ok_or_else(|| bug("scope entry after terminator"))?;
        self.function.blocks[current.0]
            .instructions
            .push(Instruction {
                result: None,
                kind: InstructionKind::EnterScope(self.scope),
                scope: self.scope,
                span: block.span,
            });
        self.statements(&block.statements)?;
        if self.current.is_some() {
            self.leave_to(parent, block.span)?;
        }
        self.scope = parent;
        Ok(())
    }
    fn statement(&mut self, statement: &ast::Statement) -> Result<(), ValidationError> {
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
                if value.ty.is_aggregate() {
                    let place = self.save(value, expr.span)?;
                    self.effect(InstructionKind::Destroy(place), expr.span)?;
                }
                self.effect(InstructionKind::EndExpression, statement.span)?;
            }
            ast::StatementKind::Write { target, value } => {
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
            ast::StatementKind::Block(block) => self.lexical_block(block)?,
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
        }
        Ok(())
    }
    fn expression(&mut self, expr: &ast::Expr) -> Result<Value, ValidationError> {
        let ty = self.records.ty(expr.span)?;
        let value = match &expr.kind {
            ast::ExprKind::Borrow { mutable, operand } => {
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
            ast::ExprKind::Construct { fields, .. } => {
                let Type::Struct(nominal) = ty else {
                    return Err(bug("constructor type"));
                };
                let mut saved = Vec::new();
                for (field, expr) in fields {
                    let Some(Resolution::Field(_, index)) = self.records.uses.get(&field.span)
                    else {
                        return Err(bug("field resolution"));
                    };
                    let index = **index;
                    let value = self.expression(expr)?;
                    saved.push((index, self.save(value, expr.span)?, expr.span));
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
                let n = digits
                    .parse::<i128>()
                    .map_err(|_| bug("invalid checked integer literal"))?;
                self.emit(InstructionKind::Const(Constant::Integer(n)), ty, expr.span)?
            }
            ast::ExprKind::Boolean(b) => {
                self.emit(InstructionKind::Const(Constant::Boolean(*b)), ty, expr.span)?
            }
            ast::ExprKind::Name(name) => {
                if let Some(Resolution::Constant(id)) = self.records.uses.get(&name.span) {
                    let value = self
                        .constants
                        .get(*id)
                        .ok_or_else(|| bug("invalid checked constant identity"))?
                        .value;
                    if value.ty() != ty {
                        return Err(bug("checked constant type mismatch"));
                    }
                    self.emit(InstructionKind::Const(value.ir_constant()), ty, expr.span)?
                } else {
                    self.load(self.records.place(name.span)?, expr.span)?
                }
            }
            ast::ExprKind::Group(inner) => self.expression(inner)?,
            ast::ExprKind::Unary { op, operand } => {
                if let (ast::UnaryOp::Negate, ast::ExprKind::Integer(digits)) = (op, &operand.kind)
                {
                    // Literal sign resolution, not arithmetic constant folding.
                    // u64-sized magnitudes fit i128, including both signed minima.
                    let magnitude = digits
                        .parse::<i128>()
                        .map_err(|_| bug("invalid checked signed literal"))?;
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
            ast::ExprKind::Binary {
                op: ast::BinaryOp::ShortCircuitAnd,
                left,
                right,
            } => self.short_circuit(left, right, false, expr.span)?,
            ast::ExprKind::Binary {
                op: ast::BinaryOp::ShortCircuitOr,
                left,
                right,
            } => self.short_circuit(left, right, true, expr.span)?,
            ast::ExprKind::Binary { op, left, right } => {
                let left_value = self.expression(left)?;
                // Save before the next operand: it may introduce blocks. This
                // also preserves the pre-RHS value if a future call mutates data.
                let saved = self.save(left_value, left.span)?;
                let right_value = self.expression(right)?;
                let left_value = self.load(saved, left.span)?;
                self.emit(
                    InstructionKind::Binary {
                        op: binary(*op)?,
                        left: left_value.id,
                        right: right_value.id,
                    },
                    ty,
                    expr.span,
                )?
            }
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
        };
        if let Some(widening) = self.records.widenings.get(&expr.span).cloned() {
            if value.ty != widening.from {
                return Err(bug("widening record disagrees with expression type"));
            }
            self.emit(InstructionKind::Widen(value.id), widening.to, expr.span)
        } else {
            Ok(value)
        }
    }
    fn short_circuit(
        &mut self,
        left: &ast::Expr,
        right: &ast::Expr,
        skip_value: bool,
        span: Span,
    ) -> Result<Value, ValidationError> {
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
fn binary(op: ast::BinaryOp) -> Result<BinaryOp, ValidationError> {
    Ok(match op {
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
