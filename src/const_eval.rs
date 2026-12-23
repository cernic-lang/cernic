//! Required constant evaluation, separate from ordinary runtime expressions.
use crate::{
    aggregate::{Capabilities, Types},
    ast::{BinaryOp, Expr, ExprKind, ProjectionKind, UnaryOp},
    constant_values::ValueArena,
    diagnostics::{Diagnostic, Phase},
    semantic::{self, Type},
    source::Span,
};
use std::collections::HashMap;
pub const MAX_DEPTH: usize = 128;
pub const MAX_NODES: usize = 4096;
pub const MAX_STEPS: usize = 4096;
pub const MAX_WORK: usize = 262_144;
#[derive(Debug, Default)]
pub struct Budget {
    work: usize,
    patterns: crate::patterns::Budget,
}
fn error(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Phase::Semantic, span, message)
}
impl Budget {
    pub(crate) fn charge(&mut self, span: Span) -> Result<(), Diagnostic> {
        self.work = self
            .work
            .checked_add(1)
            .filter(|n| *n <= MAX_WORK)
            .ok_or_else(|| {
                error(
                    span,
                    "cumulative required constant work limit exceeded (262144)",
                )
            })?;
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstValue {
    EnumPayload {
        variant: crate::enums::VariantId,
        node: usize,
    },
    Enum(crate::enums::VariantId),
    Unit,
    Aggregate {
        ty: Type,
        node: usize,
    },
    I8(i8),
    U8(u8),
    I16(i16),
    U16(u16),
    I32(i32),
    I64(i64),
    U32(u32),
    U64(u64),
    Bool(bool),
}
impl ConstValue {
    pub fn ty(self) -> Type {
        match self {
            Self::EnumPayload { variant, .. } => Type::Enum(variant.nominal),
            Self::Enum(v) => Type::Enum(v.nominal),
            Self::Unit => Type::Unit,
            Self::Aggregate { ty, .. } => ty,
            Self::I8(_) => Type::I8,
            Self::U8(_) => Type::U8,
            Self::I16(_) => Type::I16,
            Self::U16(_) => Type::U16,
            Self::I32(_) => Type::I32,
            Self::I64(_) => Type::I64,
            Self::U32(_) => Type::U32,
            Self::U64(_) => Type::U64,
            Self::Bool(_) => Type::Bool,
        }
    }
    pub(crate) fn ir_constant(self) -> crate::ir::Constant {
        match self {
            Self::EnumPayload { variant, .. } => crate::ir::Constant::Enum(variant),
            Self::Enum(v) => crate::ir::Constant::Enum(v),
            Self::Unit => crate::ir::Constant::Unit,
            Self::Aggregate { .. } => unreachable!("aggregate materialization uses construction"),
            Self::Bool(b) => crate::ir::Constant::Boolean(b),
            _ => crate::ir::Constant::Integer(self.magnitude(Span::new(0, 0)).expect("integer")),
        }
    }

    fn integer(n: i128, ty: Type, span: Span) -> Result<Self, Diagnostic> {
        let bad = || error(span, "constant integer is out of range for its type");
        Ok(match ty {
            Type::I8 => Self::I8(i8::try_from(n).map_err(|_| bad())?),
            Type::U8 => Self::U8(u8::try_from(n).map_err(|_| bad())?),
            Type::I16 => Self::I16(i16::try_from(n).map_err(|_| bad())?),
            Type::U16 => Self::U16(u16::try_from(n).map_err(|_| bad())?),
            Type::I32 => Self::I32(i32::try_from(n).map_err(|_| bad())?),
            Type::I64 => Self::I64(i64::try_from(n).map_err(|_| bad())?),
            Type::U32 => Self::U32(u32::try_from(n).map_err(|_| bad())?),
            Type::U64 => Self::U64(u64::try_from(n).map_err(|_| bad())?),
            _ => return Err(error(span, "constant integer type required")),
        })
    }
    pub(crate) fn magnitude(self, span: Span) -> Result<i128, Diagnostic> {
        Ok(match self {
            Self::I8(n) => i128::from(n),
            Self::U8(n) => i128::from(n),
            Self::I16(n) => i128::from(n),
            Self::U16(n) => i128::from(n),
            Self::I32(n) => i128::from(n),
            Self::I64(n) => i128::from(n),
            Self::U32(n) => i128::from(n),
            Self::U64(n) => i128::from(n),
            Self::EnumPayload { .. }
            | Self::Enum(_)
            | Self::Bool(_)
            | Self::Unit
            | Self::Aggregate { .. } => {
                return Err(error(
                    span,
                    "required length/index must have an integer result",
                ));
            }
        })
    }
    fn widen(self, to: Type, span: Span) -> Result<Self, Diagnostic> {
        Self::integer(self.magnitude(span)?, to, span)
    }
}
pub(crate) fn validate<'a>(
    expr: &'a Expr,
    budget: &mut Budget,
) -> Result<Vec<&'a crate::ast::Name>, Diagnostic> {
    let mut names = Vec::new();
    let mut pending = vec![(expr, 1usize)];
    let mut nodes = 0usize;
    while let Some((e, depth)) = pending.pop() {
        if depth > MAX_DEPTH {
            return Err(error(
                e.span,
                "constant expression depth limit exceeded (128)",
            ));
        }
        nodes = nodes
            .checked_add(1)
            .filter(|n| *n <= MAX_NODES)
            .ok_or_else(|| error(e.span, "constant expression node limit exceeded (4096)"))?;
        budget.charge(e.span)?;
        match &e.kind {
            ExprKind::Match(_) => pending.extend(e.children().into_iter().map(|e| (e, depth + 1))),
            ExprKind::Variant { .. } => {
                pending.extend(e.children().into_iter().map(|e| (e, depth + 1)))
            }
            ExprKind::Integer(_) | ExprKind::Boolean(_) => {}
            ExprKind::Convert { operand: e, .. }
            | ExprKind::Group(e)
            | ExprKind::Unary { operand: e, .. } => pending.push((e, depth + 1)),
            ExprKind::Binary { left, right, .. } => {
                pending.push((right, depth + 1));
                pending.push((left, depth + 1));
            }
            ExprKind::Name(name) => names.push(name),
            ExprKind::Call { .. } => {
                return Err(error(
                    e.span,
                    "function calls are unsupported in required constants",
                ));
            }
            ExprKind::Borrow { .. } | ExprKind::Deref(_) | ExprKind::Move(_) => {
                return Err(error(
                    e.span,
                    "ownership and reference operations are unsupported in required constants",
                ));
            }
            ExprKind::Unit => {}
            ExprKind::Construct { .. }
            | ExprKind::Array(_)
            | ExprKind::Repeat { .. }
            | ExprKind::Field { .. } => {
                pending.extend(
                    e.children()
                        .into_iter()
                        .rev()
                        .map(|child| (child, depth + 1)),
                );
            }
        }
    }
    Ok(names)
}
/// Check every operand statically, then evaluate only executed operands.
/// `context` is for explicitly typed clients/tests; required lengths/indices use None.
pub fn evaluate(
    expr: &Expr,
    context: Option<Type>,
    budget: &mut Budget,
) -> Result<ConstValue, Diagnostic> {
    evaluate_with(expr, context, budget, &unresolved)
}
fn unresolved(name: &crate::ast::Name) -> Result<ConstValue, Diagnostic> {
    Err(error(
        name.span,
        format!(
            "runtime-dependent or unresolved constant name '{}'",
            name.text
        ),
    ))
}
pub(crate) fn evaluate_with(
    expr: &Expr,
    context: Option<Type>,
    budget: &mut Budget,
    resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
) -> Result<ConstValue, Diagnostic> {
    let types = Types {
        structs: &[],
        arrays: &[],
    };
    let caps = Capabilities::derive(types).expect("empty types");
    let mut arena = ValueArena::default();
    evaluate_in(
        expr,
        context,
        budget,
        resolve,
        &mut Context {
            defaults: &HashMap::new(),
            types,
            caps: &caps,
            arena: &mut arena,
        },
    )
}
pub(crate) struct Context<'a> {
    pub defaults: &'a HashMap<(usize, usize), ConstValue>,
    pub types: Types<'a>,
    pub caps: &'a Capabilities,
    pub arena: &'a mut ValueArena,
}
pub(crate) fn integer_result(value: ConstValue, span: Span) -> Result<usize, Diagnostic> {
    let n = value.magnitude(span)?;
    if n < 0 {
        return Err(error(
            span,
            "required length/index has a negative final value",
        ));
    }
    usize::try_from(n).map_err(|_| error(span, "required length/index is unrepresentable"))
}
pub(crate) fn evaluate_in(
    expr: &Expr,
    context: Option<Type>,
    budget: &mut Budget,
    resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
    world: &mut Context<'_>,
) -> Result<ConstValue, Diagnostic> {
    // Check the whole tree before preparing nested required index/count contexts.
    // Postorder preparation avoids recursive evaluator reentry for nested indices.
    validate(expr, budget)?;
    let bound = pattern_uses(expr);
    let mut integers = HashMap::new();
    let mut pending = vec![(expr, false)];
    while let Some((e, done)) = pending.pop() {
        if !done {
            pending.push((e, true));
            pending.extend(e.children().into_iter().rev().map(|c| (c, false)));
            continue;
        }
        let required = match &e.kind {
            ExprKind::Field { field, .. } => match &field.kind {
                ProjectionKind::Index(e) => Some(e.as_ref()),
                _ => None,
            },
            ExprKind::Repeat { count, .. } => Some(count.as_ref()),
            _ => None,
        };
        if let Some(required) = required {
            let names = validate(required, budget)?;
            if names.iter().any(|n| bound.contains(&n.span)) {
                continue;
            }
            let value = evaluate_prepared(required, None, budget, resolve, world, &integers)?;
            integers.insert(required.span, integer_result(value, required.span)?);
        }
    }
    evaluate_prepared(expr, context, budget, resolve, world, &integers)
}
/// Binding identities local to this required tree, including lexical shadowing.
fn pattern_uses(expr: &Expr) -> std::collections::HashSet<Span> {
    enum Task<'a> {
        Expr(&'a Expr),
        Arm(&'a crate::ast::MatchArm),
        Pop,
    }
    let mut pending = vec![Task::Expr(expr)];
    let mut scopes: Vec<Vec<&crate::ast::Name>> = Vec::new();
    let mut found = std::collections::HashSet::new();
    while let Some(task) = pending.pop() {
        match task {
            Task::Pop => {
                scopes.pop();
            }
            Task::Arm(arm) => {
                scopes.push(arm.pattern.names());
                pending.push(Task::Pop);
                if let Some(guard) = &arm.guard {
                    pending.push(Task::Expr(guard));
                }
                if let crate::ast::MatchBody::Expression(e) = &arm.body {
                    pending.push(Task::Expr(e));
                }
            }
            Task::Expr(e) => match &e.kind {
                ExprKind::Match(m) => {
                    for arm in m.arms.iter().rev() {
                        pending.push(Task::Arm(arm));
                    }
                    pending.push(Task::Expr(&m.scrutinee));
                }
                ExprKind::Name(n) => {
                    if scopes
                        .iter()
                        .rev()
                        .any(|s| s.iter().any(|b| b.text == n.text && b.text != "_"))
                    {
                        found.insert(n.span);
                    }
                }
                _ => pending.extend(e.children().into_iter().rev().map(Task::Expr)),
            },
        }
    }
    found
}
fn evaluate_prepared(
    expr: &Expr,
    context: Option<Type>,
    budget: &mut Budget,
    resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
    world: &mut Context<'_>,
    integers: &HashMap<Span, usize>,
) -> Result<ConstValue, Diagnostic> {
    let mut selections = HashMap::new();
    let mut typing = Typing {
        defaults: world.defaults,
        budget,
        types: world.types,
        caps: world.caps,
        integers,
    };
    let info = type_check_in(expr, context, resolve, &mut typing, &mut selections)?;
    let types = info.expressions.iter().map(|e| (e.span, e.ty)).collect();
    let widenings = info.widenings.iter().map(|w| (w.span, w.to)).collect();
    Evaluator {
        required_patterns: info.required_patterns,
        matches: info.matches,
        bindings: Vec::new(),
        variants: info.variants,
        constructions: info.constructions,
        resolve,
        types,
        widenings,
        budget,
        steps: 0,
        selections,
        arena: world.arena,
    }
    .expression(expr)
}

#[cfg(test)]
pub(crate) fn required_integer(expr: &Expr, budget: &mut Budget) -> Result<usize, Diagnostic> {
    required_integer_with(expr, budget, &unresolved)
}
#[cfg(test)]
pub(crate) fn required_integer_with(
    expr: &Expr,
    budget: &mut Budget,
    resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
) -> Result<usize, Diagnostic> {
    let n = evaluate_with(expr, None, budget, resolve)?.magnitude(expr.span)?;
    if n < 0 {
        return Err(error(
            expr.span,
            "required length/index has a negative final value",
        ));
    }
    usize::try_from(n).map_err(|_| error(expr.span, "required length/index is unrepresentable"))
}
struct Evaluator<'a> {
    required_patterns: HashMap<Span, crate::patterns::RequiredPlan>,
    matches: HashMap<Span, crate::enums::MatchPlan>,
    bindings: Vec<HashMap<String, ConstValue>>,
    variants: HashMap<Span, (crate::enums::VariantId, Vec<usize>)>,
    constructions: HashMap<Span, semantic::ConstructionPlan>,
    selections: HashMap<Span, usize>,
    arena: &'a mut ValueArena,
    resolve: &'a dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
    types: HashMap<Span, Type>,
    widenings: HashMap<Span, Type>,
    budget: &'a mut Budget,
    steps: usize,
}
// Preserve every grouping node for typing, widening and executed-visit accounting.
// Unlike ordinary place inspection, required evaluation must retain these records.
fn projection_prefix(mut base: &Expr) -> Result<(&Expr, Vec<&Expr>), Diagnostic> {
    let mut nodes = Vec::new();
    let mut fields = 0;
    loop {
        let next = match &base.kind {
            ExprKind::Field { owner, .. } => {
                if fields == crate::aggregate::MAX_DEPTH {
                    return Err(error(
                        base.span,
                        "projection path resource limit exceeded (64)",
                    ));
                }
                fields += 1;
                owner.as_ref()
            }
            ExprKind::Group(inner) => inner.as_ref(),
            _ => break,
        };
        if nodes.len() == MAX_DEPTH {
            return Err(error(
                base.span,
                "constant expression depth limit exceeded (128)",
            ));
        }
        nodes.push(base);
        base = next;
    }
    Ok((base, nodes))
}
impl Evaluator<'_> {
    fn match_value(&mut self, m: &crate::ast::Match) -> Result<ConstValue, Diagnostic> {
        if self.required_patterns.contains_key(&m.span) {
            return self.advanced_match(m);
        }
        let scrutinee = self.expression(&m.scrutinee)?;
        let (ConstValue::Enum(variant) | ConstValue::EnumPayload { variant, .. }) = scrutinee
        else {
            return Err(error(m.span, "required match enum identity"));
        };
        let plan = &self.matches[&m.span];
        let selected = plan.cases[variant.index];
        let arm = &m.arms[selected];
        let names = arm.pattern.names();
        let children = self.arena.children(scrutinee);
        let mut bindings = HashMap::new();
        for (component, binding) in plan.arms[selected].bindings.iter().enumerate() {
            if let Some(binding) = binding {
                bindings.insert(names[*binding].text.clone(), children[component]);
            }
        }
        self.bindings.push(bindings);
        let crate::ast::MatchBody::Expression(expr) = &arm.body else {
            return Err(error(arm.span, "required match needs expression arms"));
        };
        let value = self.expression(expr);
        self.bindings.pop();
        value
    }
    fn advanced_match(&mut self, m: &crate::ast::Match) -> Result<ConstValue, Diagnostic> {
        let value = self.expression(&m.scrutinee)?;
        let plan = self.required_patterns[&m.span].clone();
        for (arm, pattern) in m.arms.iter().zip(&plan.arms) {
            self.step(arm.span)?;
            let Some(bindings) = crate::patterns::constant_bindings(
                pattern,
                value,
                self.arena,
                &mut self.budget.patterns,
            )?
            else {
                continue;
            };
            self.bindings.push(bindings.into_iter().collect());
            let selected = if let Some(guard) = &arm.guard {
                match self.expression(guard)? {
                    ConstValue::Bool(b) => b,
                    _ => return Err(error(guard.span, "match guard requires bool")),
                }
            } else {
                true
            };
            if selected {
                let crate::ast::MatchBody::Expression(e) = &arm.body else {
                    return Err(error(arm.span, "required match needs expression arms"));
                };
                let result = self.expression(e);
                self.bindings.pop();
                return result;
            }
            self.bindings.pop();
        }
        Err(error(m.span, "required match has no selected arm"))
    }
    fn variant(&mut self, e: &Expr) -> Result<ConstValue, Diagnostic> {
        let (variant, order) = self.variants[&e.span].clone();
        if order.is_empty() {
            return Ok(ConstValue::Enum(variant));
        }
        let mut children = vec![ConstValue::Unit; order.len()];
        for (index, expr) in order.into_iter().zip(e.children()) {
            children[index] = self.expression(expr)?;
        }
        let ConstValue::Aggregate { node, .. } =
            self.arena
                .insert(Type::Enum(variant.nominal), children, e.span)?
        else {
            unreachable!()
        };
        Ok(ConstValue::EnumPayload { variant, node })
    }
    fn step(&mut self, span: Span) -> Result<(), Diagnostic> {
        self.steps = self
            .steps
            .checked_add(1)
            .filter(|n| *n <= MAX_STEPS)
            .ok_or_else(|| error(span, "constant evaluation step limit exceeded (4096)"))?;
        self.budget.charge(span)
    }
    fn aggregate(&mut self, e: &Expr) -> Result<ConstValue, Diagnostic> {
        Ok(match &e.kind {
            ExprKind::Construct { fields, .. } => {
                let plan = self.constructions[&e.span].clone();
                let mut children = vec![ConstValue::Unit; plan.fields.len()];
                for (field, initializer) in plan.fields {
                    children[field] = match initializer {
                        semantic::FieldInitializer::Explicit(index) => {
                            self.expression(&fields[index].1)?
                        }
                        semantic::FieldInitializer::Default(value) => {
                            self.budget.charge(e.span)?;
                            value
                        }
                    };
                }
                self.arena.insert(self.types[&e.span], children, e.span)?
            }
            ExprKind::Array(elements) => {
                let mut children = Vec::with_capacity(elements.len());
                for element in elements {
                    children.push(self.expression(element)?);
                }
                self.arena.insert(self.types[&e.span], children, e.span)?
            }
            ExprKind::Repeat {
                value,
                count: count_expr,
            } => {
                let count = self.selections[&e.span];
                if self.types.contains_key(&count_expr.span) {
                    let actual = integer_result(self.expression(count_expr)?, count_expr.span)?;
                    if actual != count {
                        return Err(error(
                            count_expr.span,
                            "array repetition count does not match declared length",
                        ));
                    }
                }
                let children = if count == 0 {
                    Vec::new()
                } else {
                    vec![self.expression(value)?; count]
                };
                self.arena.insert(self.types[&e.span], children, e.span)?
            }
            _ => unreachable!("aggregate expression"),
        })
    }
    fn projection(&mut self, e: &Expr) -> Result<ConstValue, Diagnostic> {
        let (base, nodes) = projection_prefix(e)?;
        // expression already charged the outer node. Retain the original preorder
        // charges before evaluating the base and applying selections on the way out.
        for node in nodes.iter().skip(1) {
            self.step(node.span)?;
        }
        let mut value = self.expression(base)?;
        for (index, node) in nodes.into_iter().enumerate().rev() {
            if let ExprKind::Field { field, .. } = &node.kind {
                let selected = if let Some(index) = self.selections.get(&field.span) {
                    *index
                } else if let ProjectionKind::Index(index) = &field.kind {
                    integer_result(self.expression(index)?, index.span)?
                } else {
                    return Err(error(field.span, "missing constant field identity"));
                };
                value = *self
                    .arena
                    .children(value)
                    .get(selected)
                    .ok_or_else(|| error(field.span, "constant array index out of bounds"))?;
            }
            if index != 0
                && let Some(to) = self.widenings.get(&node.span)
            {
                value = value.widen(*to, node.span)?;
            }
        }
        Ok(value)
    }
    fn conversion(&mut self, e: &Expr) -> Result<ConstValue, Diagnostic> {
        let ExprKind::Convert {
            policy, operand, ..
        } = &e.kind
        else {
            unreachable!()
        };
        let value = self.expression(operand)?.magnitude(operand.span)?;
        let ty = self.types[&e.span];
        let n = ty
            .integer()
            .expect("checked integer destination")
            .convert(value, *policy)
            .ok_or_else(|| error(e.span, "checked integer conversion out of range"))?;
        ConstValue::integer(n, ty, e.span)
    }
    fn expression(&mut self, e: &Expr) -> Result<ConstValue, Diagnostic> {
        self.step(e.span)?;
        let value = match &e.kind {
            ExprKind::Integer(n) => ConstValue::integer(
                i128::from(
                    crate::integer::literal_magnitude(n).map_err(|m| error(e.span, m.message()))?,
                ),
                self.types[&e.span],
                e.span,
            )?,
            ExprKind::Match(m) => self.match_value(m)?,
            ExprKind::Variant { .. } => self.variant(e)?,
            ExprKind::Unit => ConstValue::Unit,
            ExprKind::Construct { .. } | ExprKind::Array(_) | ExprKind::Repeat { .. } => {
                self.aggregate(e)?
            }
            ExprKind::Convert { .. } => self.conversion(e)?,
            ExprKind::Field { .. } => self.projection(e)?,
            ExprKind::Boolean(b) => ConstValue::Bool(*b),
            ExprKind::Name(name) => match self
                .bindings
                .iter()
                .rev()
                .find_map(|scope| scope.get(&name.text))
                .copied()
            {
                Some(value) => value,
                None => (self.resolve)(name)?,
            },
            ExprKind::Group(inner) => self.expression(inner)?,
            ExprKind::Unary {
                op: UnaryOp::Negate,
                operand,
            } if matches!(operand.kind, ExprKind::Integer(_)) => {
                self.step(operand.span)?;
                let ExprKind::Integer(n) = &operand.kind else {
                    unreachable!()
                };
                let n = i128::from(
                    crate::integer::literal_magnitude(n).map_err(|m| error(e.span, m.message()))?,
                );
                ConstValue::integer(-n, self.types[&e.span], e.span)?
            }
            ExprKind::Unary { op, operand } => unary(*op, self.expression(operand)?, e.span)?,
            ExprKind::Binary { op, left, right } => {
                let a = self.expression(left)?;
                match (op, a) {
                    (BinaryOp::ShortCircuitAnd, ConstValue::Bool(false)) => a,
                    (BinaryOp::ShortCircuitOr, ConstValue::Bool(true)) => a,
                    _ => binary(*op, a, self.expression(right)?, e.span)?,
                }
            }
            _ => unreachable!("validated primitive constant"),
        };
        if let Some(to) = self.widenings.get(&e.span) {
            value.widen(*to, e.span)
        } else {
            Ok(value)
        }
    }
}
fn unary(op: UnaryOp, a: ConstValue, span: Span) -> Result<ConstValue, Diagnostic> {
    let bad = || error(span, "constant negation overflow");
    Ok(match (op, a) {
        (UnaryOp::Complement, ConstValue::I8(a)) => ConstValue::I8(!a),
        (UnaryOp::Complement, ConstValue::U8(a)) => ConstValue::U8(!a),
        (UnaryOp::Complement, ConstValue::I16(a)) => ConstValue::I16(!a),
        (UnaryOp::Complement, ConstValue::U16(a)) => ConstValue::U16(!a),
        (UnaryOp::Complement, ConstValue::I32(a)) => ConstValue::I32(!a),
        (UnaryOp::Complement, ConstValue::I64(a)) => ConstValue::I64(!a),
        (UnaryOp::Complement, ConstValue::U32(a)) => ConstValue::U32(!a),
        (UnaryOp::Complement, ConstValue::U64(a)) => ConstValue::U64(!a),
        (UnaryOp::Not, ConstValue::Bool(a)) => ConstValue::Bool(!a),
        (UnaryOp::Negate, ConstValue::I8(a)) => ConstValue::I8(a.checked_neg().ok_or_else(bad)?),
        (UnaryOp::Negate, ConstValue::I16(a)) => ConstValue::I16(a.checked_neg().ok_or_else(bad)?),
        (UnaryOp::Negate, ConstValue::I32(a)) => ConstValue::I32(a.checked_neg().ok_or_else(bad)?),
        (UnaryOp::Negate, ConstValue::I64(a)) => ConstValue::I64(a.checked_neg().ok_or_else(bad)?),
        _ => return Err(error(span, "invalid constant unary operand type")),
    })
}
fn binary(
    op: BinaryOp,
    a: ConstValue,
    b: ConstValue,
    span: Span,
) -> Result<ConstValue, Diagnostic> {
    use BinaryOp::*;
    if let (ConstValue::Enum(a), ConstValue::Enum(b)) = (a, b) {
        if a.nominal != b.nominal || !matches!(op, Equal | NotEqual) {
            return Err(error(
                span,
                "enum equality requires the exact same nominal type",
            ));
        }
        return Ok(ConstValue::Bool((a == b) == (op == Equal)));
    }
    if semantic::shift_operation(op) {
        let count = b.magnitude(span)?;
        let integer = a
            .ty()
            .integer()
            .ok_or_else(|| error(span, "shift left operand must be an integer"))?;
        if count < 0 {
            return Err(error(span, "negative shift count"));
        }
        let value = integer
            .shift(a.magnitude(span)?, count, op == ShiftRight)
            .ok_or_else(|| error(span, "shift count must be less than the left operand width"))?;
        return ConstValue::integer(value, a.ty(), span);
    }
    macro_rules! integers {
        ($a:expr,$b:expr,$kind:ident) => {{
            let (a, b) = ($a, $b);
            if matches!(op, Divide | Remainder) && b == 0 {
                return Err(error(
                    span,
                    if op == Divide {
                        "constant division by zero"
                    } else {
                        "constant remainder by zero"
                    },
                ));
            }
            match op {
                BitAnd => ConstValue::$kind(a & b),
                BitOr => ConstValue::$kind(a | b),
                BitXor => ConstValue::$kind(a ^ b),
                Equal => ConstValue::Bool(a == b),
                NotEqual => ConstValue::Bool(a != b),
                Less => ConstValue::Bool(a < b),
                LessEqual => ConstValue::Bool(a <= b),
                Greater => ConstValue::Bool(a > b),
                GreaterEqual => ConstValue::Bool(a >= b),
                Add | Subtract | Multiply | Divide | Remainder => {
                    let n = match op {
                        Add => a.checked_add(b),
                        Subtract => a.checked_sub(b),
                        Multiply => a.checked_mul(b),
                        Divide => a.checked_div(b),
                        Remainder => Some(a.checked_rem(b).unwrap_or(0)),
                        _ => unreachable!(),
                    };
                    ConstValue::$kind(n.ok_or_else(|| {
                        error(
                            span,
                            match op {
                                Subtract => "constant subtraction overflow/underflow",
                                Multiply => "constant multiplication overflow",
                                Divide => "constant signed division overflow",
                                _ => "constant addition overflow",
                            },
                        )
                    })?)
                }
                _ => return Err(error(span, "invalid constant integer operator")),
            }
        }};
    }
    Ok(match (a, b) {
        (ConstValue::I8(a), ConstValue::I8(b)) => integers!(a, b, I8),
        (ConstValue::U8(a), ConstValue::U8(b)) => integers!(a, b, U8),
        (ConstValue::I16(a), ConstValue::I16(b)) => integers!(a, b, I16),
        (ConstValue::U16(a), ConstValue::U16(b)) => integers!(a, b, U16),
        (ConstValue::I32(a), ConstValue::I32(b)) => integers!(a, b, I32),
        (ConstValue::I64(a), ConstValue::I64(b)) => integers!(a, b, I64),
        (ConstValue::U32(a), ConstValue::U32(b)) => integers!(a, b, U32),
        (ConstValue::U64(a), ConstValue::U64(b)) => integers!(a, b, U64),
        (ConstValue::Bool(a), ConstValue::Bool(b)) => ConstValue::Bool(match op {
            Equal => a == b,
            NotEqual => a != b,
            ShortCircuitAnd => a && b,
            ShortCircuitOr => a || b,
            _ => return Err(error(span, "invalid constant Boolean operator")),
        }),
        _ => return Err(error(span, "incompatible constant operand types")),
    })
}

// Small primitive-only traversal avoids the much larger runtime checker's stack
// frames. Literal range and operator compatibility policy remain shared.
struct Typing<'a> {
    defaults: &'a HashMap<(usize, usize), ConstValue>,
    budget: &'a mut Budget,
    types: Types<'a>,
    caps: &'a Capabilities,
    integers: &'a HashMap<Span, usize>,
}
#[cfg(test)]
fn type_check(
    expr: &Expr,
    context: Option<Type>,
    resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
) -> Result<semantic::FunctionSemantics, Diagnostic> {
    let types = Types {
        structs: &[],
        arrays: &[],
    };
    let caps = Capabilities::derive(types).unwrap();
    type_check_in(
        expr,
        context,
        resolve,
        &mut Typing {
            defaults: &HashMap::new(),
            budget: &mut Budget::default(),
            types,
            caps: &caps,
            integers: &HashMap::new(),
        },
        &mut HashMap::new(),
    )
}
fn type_check_in(
    expr: &Expr,
    context: Option<Type>,
    resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
    world: &mut Typing<'_>,
    selections: &mut HashMap<Span, usize>,
) -> Result<semantic::FunctionSemantics, Diagnostic> {
    fn established(
        e: &Expr,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
    ) -> Result<Option<Type>, Diagnostic> {
        Ok(match &e.kind {
            ExprKind::Match(m) => established_match(m, resolve, world)?,
            ExprKind::Convert { destination, .. } => {
                Some(semantic::conversion_type(destination, world.types)?)
            }
            ExprKind::Variant {
                nominal, variant, ..
            } => Some(Type::Enum(
                crate::enums::resolve(nominal, variant, world.types)?.nominal,
            )),
            ExprKind::Unit => Some(Type::Unit),
            ExprKind::Array(_) | ExprKind::Repeat { .. } => None,
            ExprKind::Construct { name, .. } => Some(semantic::type_name(name, world.types)?),
            ExprKind::Field { .. } => {
                let (base, nodes) = projection_prefix(e)?;
                let mut ty = established(base, resolve, world)?;
                for node in nodes.into_iter().rev() {
                    if let ExprKind::Field { owner, field } = &node.kind {
                        let owner_ty = ty.ok_or_else(|| {
                            error(
                                owner.span,
                                "constant projection requires an established aggregate type",
                            )
                        })?;
                        if let ProjectionKind::Index(index) = &field.kind
                            && !world.integers.contains_key(&index.span)
                        {
                            let Type::Array(id) = owner_ty else {
                                return Err(error(
                                    field.span,
                                    "index projection requires an array",
                                ));
                            };
                            ty = Some(world.types.arrays[id].element);
                            continue;
                        }
                        ty = Some(
                            semantic::resolve_projection(
                                owner_ty,
                                field,
                                world.types,
                                world.integers,
                            )?
                            .1,
                        );
                    }
                }
                ty
            }
            ExprKind::Integer(_) => None,
            ExprKind::Name(name) => Some(resolve(name)?.ty()),
            ExprKind::Boolean(_)
            | ExprKind::Unary {
                op: UnaryOp::Not, ..
            } => Some(Type::Bool),
            ExprKind::Group(e) | ExprKind::Unary { operand: e, .. } => {
                established(e, resolve, world)?
            }
            ExprKind::Binary { op, left, .. } if semantic::shift_operation(*op) => {
                established(left, resolve, world)?
            }
            ExprKind::Binary { op, left, right } if semantic::integer_operation(*op) => {
                semantic::established_operands(
                    *op,
                    established(left, resolve, world)?,
                    established(right, resolve, world)?,
                    e.span,
                )?
            }
            ExprKind::Binary { .. } => Some(Type::Bool),
            _ => unreachable!("validated eligibility"),
        })
    }
    fn advanced_scopes(
        m: &crate::ast::Match,
        ty: Type,
        world: &mut Typing<'_>,
    ) -> Result<
        (
            crate::patterns::RequiredPlan,
            Vec<HashMap<String, ConstValue>>,
        ),
        Diagnostic,
    > {
        let plan =
            crate::patterns::required(m, ty, world.types, world.caps, &mut world.budget.patterns)?;
        let mut scopes = Vec::new();
        for p in &plan.arms {
            let mut scope = HashMap::new();
            for (n, t, _) in crate::patterns::bindings(p, &mut world.budget.patterns)? {
                scope.insert(
                    n.text,
                    ConstValue::Aggregate {
                        ty: t,
                        node: usize::MAX,
                    },
                );
            }
            scopes.push(scope);
        }
        Ok((plan, scopes))
    }
    fn advanced_established(
        m: &crate::ast::Match,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
    ) -> Result<Option<Type>, Diagnostic> {
        let ty = established(&m.scrutinee, resolve, world)?.unwrap_or(Type::I32);
        let (_, scopes) = advanced_scopes(m, ty, world)?;
        let mut known = Vec::new();
        for (arm, scope) in m.arms.iter().zip(&scopes) {
            let local = |n: &crate::ast::Name| {
                scope
                    .get(&n.text)
                    .copied()
                    .map(Ok)
                    .unwrap_or_else(|| resolve(n))
            };
            let crate::ast::MatchBody::Expression(e) = &arm.body else {
                return Err(error(arm.span, "required match needs expression arms"));
            };
            if let Some(t) = established(e, &local, world)? {
                known.push(t);
            }
        }
        let result = known
            .iter()
            .copied()
            .find(|to| known.iter().all(|from| from == to || from.widens_to(*to)));
        if result.is_none() && !known.is_empty() {
            return Err(error(m.span, "incompatible match result types"));
        }
        Ok(result)
    }
    fn advanced_value(
        m: &crate::ast::Match,
        context: Option<Type>,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        let ty = visit(&m.scrutinee, None, info, resolve, world, selections)?;
        let (plan, scopes) = advanced_scopes(m, ty, world)?;
        let mut known = Vec::new();
        for (arm, scope) in m.arms.iter().zip(&scopes) {
            let local = |n: &crate::ast::Name| {
                scope
                    .get(&n.text)
                    .copied()
                    .map(Ok)
                    .unwrap_or_else(|| resolve(n))
            };
            let crate::ast::MatchBody::Expression(e) = &arm.body else {
                return Err(error(arm.span, "required match needs expression arms"));
            };
            if let Some(t) = established(e, &local, world)? {
                known.push(t);
            }
        }
        let mut result = context.or_else(|| {
            known
                .iter()
                .copied()
                .find(|to| known.iter().all(|from| from == to || from.widens_to(*to)))
        });
        if result.is_none() && !known.is_empty() {
            return Err(error(m.span, "incompatible match result types"));
        }
        for (arm, scope) in m.arms.iter().zip(&scopes) {
            let local = |n: &crate::ast::Name| {
                scope
                    .get(&n.text)
                    .copied()
                    .map(Ok)
                    .unwrap_or_else(|| resolve(n))
            };
            if let Some(guard) = &arm.guard {
                let actual = visit(guard, Some(Type::Bool), info, &local, world, selections)?;
                adapt(guard, actual, Type::Bool, info)?;
            }
            let crate::ast::MatchBody::Expression(e) = &arm.body else {
                unreachable!()
            };
            let actual = visit(e, result, info, &local, world, selections)?;
            adapt(e, actual, *result.get_or_insert(actual), info)?;
        }
        info.required_patterns.insert(m.span, plan);
        Ok(result.unwrap_or(Type::Unit))
    }
    fn established_match(
        m: &crate::ast::Match,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
    ) -> Result<Option<Type>, Diagnostic> {
        if crate::patterns::advanced(m)
            || m.arms
                .iter()
                .all(|a| matches!(a.pattern, crate::ast::Pattern::Wildcard(_)))
                && !matches!(
                    established(&m.scrutinee, resolve, world)?,
                    Some(Type::Enum(_))
                )
        {
            return advanced_established(m, resolve, world);
        }
        let Some(Type::Enum(n)) = established(&m.scrutinee, resolve, world)? else {
            return Err(error(m.span, "match requires an enum scrutinee"));
        };
        for _ in 0..world.types.structs[n].variants.as_ref().unwrap().len() + m.arms.len() {
            world.budget.charge(m.span)?;
        }
        let (patterns, _) = crate::enums::patterns(m, n, world.types, false)?;
        let mut known = Vec::new();
        for (arm, pattern) in m.arms.iter().zip(patterns) {
            let mut scope = HashMap::new();
            for (component, name) in pattern.names.into_iter().enumerate() {
                world.budget.charge(arm.span)?;
                if let Some(name) = name {
                    let ty = world.types.structs[n].variants.as_ref().unwrap()
                        [pattern.variant.unwrap()]
                    .fields[component]
                        .1;
                    scope.insert(
                        name.text,
                        ConstValue::Aggregate {
                            ty,
                            node: usize::MAX,
                        },
                    );
                }
            }
            let local = |name: &crate::ast::Name| {
                scope
                    .get(&name.text)
                    .copied()
                    .map(Ok)
                    .unwrap_or_else(|| resolve(name))
            };
            let crate::ast::MatchBody::Expression(e) = &arm.body else {
                return Err(error(arm.span, "required match needs expression arms"));
            };
            if let Some(ty) = established(e, &local, world)? {
                known.push(ty);
            }
        }
        let result = known
            .iter()
            .copied()
            .find(|to| known.iter().all(|from| from == to || from.widens_to(*to)));
        if result.is_none() && !known.is_empty() {
            return Err(error(m.span, "incompatible match result types"));
        }
        Ok(result)
    }
    fn adapt(
        e: &Expr,
        from: Type,
        to: Type,
        info: &mut semantic::FunctionSemantics,
    ) -> Result<(), Diagnostic> {
        if from != to {
            if !from.widens_to(to) {
                return Err(error(
                    e.span,
                    format!("incompatible constant operand: expected {to}, found {from}"),
                ));
            }
            info.widenings.push(semantic::Widening {
                span: e.span,
                from,
                to,
            });
        }
        Ok(())
    }
    fn aggregate(
        e: &Expr,
        context: Option<Type>,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        Ok(match &e.kind {
            ExprKind::Construct { name, fields } => {
                let Type::Struct(id) = semantic::type_name(name, world.types)? else {
                    return Err(error(name.span, "construction requires a struct type"));
                };
                let ty = Type::Struct(id);
                if let Some(reason) = world.caps.materialization_error(ty, world.types) {
                    return Err(error(e.span, reason));
                }
                let declaration = &world.types.structs[id];
                let mut seen = std::collections::HashSet::new();
                let mut plan = semantic::ConstructionPlan {
                    nominal: id,
                    fields: Vec::new(),
                };
                for (written, (field, value)) in fields.iter().enumerate() {
                    let index = declaration
                        .fields
                        .iter()
                        .position(|(n, _)| n == &field.text)
                        .ok_or_else(|| error(field.span, "unknown initializer field"))?;
                    if !seen.insert(index) {
                        return Err(error(field.span, "duplicate initializer field"));
                    }
                    let expected = declaration.fields[index].1;
                    let actual = visit(value, Some(expected), info, resolve, world, selections)?;
                    adapt(value, actual, expected, info)?;
                    selections.insert(field.span, index);
                    plan.fields
                        .push((index, semantic::FieldInitializer::Explicit(written)));
                }
                for index in 0..declaration.fields.len() {
                    world.budget.charge(e.span)?;
                    if seen.contains(&index) {
                        continue;
                    }
                    let value = *world.defaults.get(&(id, index)).ok_or_else(|| {
                        error(
                            e.span,
                            format!(
                                "missing initializer field '{}'",
                                declaration.fields[index].0
                            ),
                        )
                    })?;
                    plan.fields
                        .push((index, semantic::FieldInitializer::Default(value)));
                }
                info.constructions.insert(e.span, plan);
                ty
            }
            ExprKind::Array(_) | ExprKind::Repeat { .. } => {
                let Some(Type::Array(id)) = context else {
                    return Err(error(
                        e.span,
                        "array literal requires an expected array type",
                    ));
                };
                let ty = Type::Array(id);
                let array = world.types.arrays[id];
                if let Some(reason) = world.caps.materialization_error(ty, world.types) {
                    return Err(error(e.span, reason));
                }
                match &e.kind {
                    ExprKind::Array(elements) => {
                        if elements.len() != array.length {
                            return Err(error(
                                e.span,
                                "array initializer count does not match declared length",
                            ));
                        }
                        for value in elements {
                            let actual = visit(
                                value,
                                Some(array.element),
                                info,
                                resolve,
                                world,
                                selections,
                            )?;
                            adapt(value, actual, array.element, info)?;
                        }
                    }
                    ExprKind::Repeat { value, count } => {
                        let count = if let Some(count) = world.integers.get(&count.span) {
                            *count
                        } else {
                            if !visit(count, None, info, resolve, world, selections)?.is_integer() {
                                return Err(error(
                                    count.span,
                                    "required repetition count must be an integer",
                                ));
                            }
                            array.length
                        };
                        if count != array.length {
                            return Err(error(
                                e.span,
                                "array repetition count does not match declared length",
                            ));
                        }
                        if !world.caps.get(array.element).copy {
                            return Err(error(
                                value.span,
                                "array repetition requires a Copy element type at every length",
                            ));
                        }
                        let actual =
                            visit(value, Some(array.element), info, resolve, world, selections)?;
                        adapt(value, actual, array.element, info)?;
                        selections.insert(e.span, count);
                    }
                    _ => unreachable!(),
                }
                ty
            }
            _ => unreachable!("aggregate expression"),
        })
    }
    fn projection(
        e: &Expr,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        let (base, nodes) = projection_prefix(e)?;
        let mut ty = visit(base, None, info, resolve, world, selections)?;
        for (index, node) in nodes.into_iter().enumerate().rev() {
            if let ExprKind::Field { field, .. } = &node.kind {
                if let ProjectionKind::Index(index) = &field.kind
                    && !world.integers.contains_key(&index.span)
                {
                    let Type::Array(id) = ty else {
                        return Err(error(field.span, "index projection requires an array"));
                    };
                    if world.types.arrays[id].length == 0 {
                        return Err(error(field.span, "constant array index out of bounds"));
                    }
                    if !visit(index, None, info, resolve, world, selections)?.is_integer() {
                        return Err(error(
                            index.span,
                            "required index must have an integer result",
                        ));
                    }
                    ty = world.types.arrays[id].element;
                    if index.span != node.span {
                        info.expressions.push(semantic::ExpressionType {
                            span: node.span,
                            ty,
                        });
                    }
                    continue;
                }
                let (step, next) =
                    semantic::resolve_projection(ty, field, world.types, world.integers)?;
                let (crate::aggregate::ProjectionStep::Field(selected)
                | crate::aggregate::ProjectionStep::Index(selected)) = step
                else {
                    return Err(error(e.span, "invalid constant projection"));
                };
                selections.insert(field.span, selected);
                ty = next;
            }
            if index != 0 {
                info.expressions.push(semantic::ExpressionType {
                    span: node.span,
                    ty,
                });
            }
        }
        Ok(ty)
    }
    fn primitive(
        e: &Expr,
        context: Option<Type>,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        Ok(match &e.kind {
            ExprKind::Integer(n) => {
                let ty = context.filter(|t| t.is_integer()).unwrap_or(Type::I32);
                semantic::literal(n, false, ty, e.span)?;
                ty
            }
            ExprKind::Variant {
                nominal,
                variant,
                payload,
            } => {
                let v = crate::enums::resolve(nominal, variant, world.types)?;
                if let Some(message) = world
                    .caps
                    .materialization_error(Type::Enum(v.nominal), world.types)
                {
                    return Err(error(e.span, message));
                }
                let declaration = v.declaration(world.types).unwrap().clone();
                let arguments = crate::enums::arguments(&declaration, payload, e.span)?;
                let order = arguments.iter().map(|(i, _)| *i).collect();
                for (i, expr) in arguments {
                    let expected = declaration.fields[i].1;
                    let actual = visit(expr, Some(expected), info, resolve, world, selections)?;
                    adapt(expr, actual, expected, info)?;
                }
                info.variants.insert(e.span, (v, order));
                selections.insert(e.span, v.index);
                Type::Enum(v.nominal)
            }
            ExprKind::Unit => Type::Unit,
            ExprKind::Boolean(_) => Type::Bool,
            ExprKind::Name(name) => resolve(name)?.ty(),
            ExprKind::Group(inner) => visit(inner, context, info, resolve, world, selections)?,
            _ => unreachable!("dispatched required expression"),
        })
    }
    fn unary_expression(
        e: &Expr,
        context: Option<Type>,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        Ok(match &e.kind {
            ExprKind::Unary {
                op: UnaryOp::Not,
                operand,
            } => {
                let t = visit(operand, Some(Type::Bool), info, resolve, world, selections)?;
                adapt(operand, t, Type::Bool, info)?;
                Type::Bool
            }
            ExprKind::Unary {
                op: UnaryOp::Complement,
                operand,
            } => {
                let ty = established(operand, resolve, world)?
                    .or(context.filter(|t| t.is_integer()))
                    .unwrap_or(Type::I32);
                if !ty.is_integer() {
                    return Err(error(e.span, "bitwise complement requires an integer"));
                }
                let t = visit(operand, Some(ty), info, resolve, world, selections)?;
                adapt(operand, t, ty, info)?;
                ty
            }
            ExprKind::Unary {
                op: UnaryOp::Negate,
                operand,
            } => {
                let ty = established(operand, resolve, world)?
                    .or(context.filter(|t| t.is_integer()))
                    .unwrap_or(Type::I32);
                if !ty.signed() {
                    return Err(error(
                        e.span,
                        "arithmetic negation requires a signed integer",
                    ));
                }
                if let ExprKind::Integer(n) = &operand.kind {
                    semantic::literal(n, true, ty, e.span)?;
                    info.expressions.push(semantic::ExpressionType {
                        span: operand.span,
                        ty,
                    });
                } else {
                    let t = visit(operand, Some(ty), info, resolve, world, selections)?;
                    adapt(operand, t, ty, info)?;
                }
                ty
            }
            _ => unreachable!("dispatched required expression"),
        })
    }
    fn shift_expression(
        e: &Expr,
        context: Option<Type>,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        let ExprKind::Binary { left, right, .. } = &e.kind else {
            unreachable!()
        };
        let left_context =
            established(left, resolve, world)?.or(context.filter(|t| t.is_integer()));
        let ty = visit(left, left_context, info, resolve, world, selections)?;
        if !ty.is_integer() {
            return Err(error(left.span, "shift left operand must be an integer"));
        }
        if !visit(right, None, info, resolve, world, selections)?.is_integer() {
            return Err(error(right.span, "shift count must be an integer"));
        }
        Ok(ty)
    }
    fn binary_expression(
        e: &Expr,
        context: Option<Type>,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        Ok(match &e.kind {
            ExprKind::Binary { op, left, right } => {
                let logical = matches!(op, BinaryOp::ShortCircuitAnd | BinaryOp::ShortCircuitOr);
                let operand = if logical {
                    Type::Bool
                } else {
                    semantic::primitive_operand_type(
                        *op,
                        established(left, resolve, world)?,
                        established(right, resolve, world)?,
                        context,
                        e.span,
                    )?
                };
                if world.types.has_payload(operand) {
                    return Err(error(e.span, "payload enum equality is unsupported"));
                }
                let a = visit(left, Some(operand), info, resolve, world, selections)?;
                let b = visit(right, Some(operand), info, resolve, world, selections)?;
                adapt(left, a, operand, info)?;
                adapt(right, b, operand, info)?;
                if semantic::integer_operation(*op) {
                    operand
                } else {
                    Type::Bool
                }
            }
            _ => unreachable!("dispatched required expression"),
        })
    }
    fn conversion(
        e: &Expr,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        let ExprKind::Convert {
            destination,
            operand,
            ..
        } = &e.kind
        else {
            unreachable!()
        };
        let ty = semantic::conversion_type(destination, world.types)?;
        if !visit(operand, None, info, resolve, world, selections)?.is_integer() {
            return Err(error(
                operand.span,
                "integer conversion requires an integer operand",
            ));
        }
        Ok(ty)
    }
    // Keep recursive dispatch separate from per-variant temporaries. Required
    // constructors and arithmetic can compose up to the existing AST boundary.
    fn match_value(
        m: &crate::ast::Match,
        context: Option<Type>,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        if crate::patterns::advanced(m)
            || m.arms
                .iter()
                .all(|a| matches!(a.pattern, crate::ast::Pattern::Wildcard(_)))
                && !matches!(
                    established(&m.scrutinee, resolve, world)?,
                    Some(Type::Enum(_))
                )
        {
            return advanced_value(m, context, info, resolve, world, selections);
        }
        let Type::Enum(nominal) = visit(&m.scrutinee, None, info, resolve, world, selections)?
        else {
            return Err(error(m.span, "match requires an enum scrutinee"));
        };
        for _ in 0..world.types.structs[nominal]
            .variants
            .as_ref()
            .unwrap()
            .len()
            + m.arms.len()
        {
            world.budget.charge(m.span)?;
        }
        for arm in &m.arms {
            for _ in 0..arm.pattern.binding_count() {
                world.budget.charge(arm.span)?;
            }
        }
        let (patterns, cases) = crate::enums::patterns(m, nominal, world.types, false)?;
        let mut scopes = Vec::new();
        let mut arms = Vec::new();
        for (arm, pattern) in m.arms.iter().zip(patterns) {
            let written = arm.pattern.names();
            let mut scope = HashMap::new();
            let mut bindings = Vec::new();
            for (component, name) in pattern.names.into_iter().enumerate() {
                if let Some(name) = name {
                    let ty = world.types.structs[nominal].variants.as_ref().unwrap()
                        [pattern.variant.unwrap()]
                    .fields[component]
                        .1;
                    if !world.caps.get(ty).copy {
                        return Err(error(
                            name.span,
                            "read-only matching cannot extract a non-Copy payload",
                        ));
                    }
                    // Type-only resolver; the sentinel arena node is never evaluated.
                    scope.insert(
                        name.text.clone(),
                        ConstValue::Aggregate {
                            ty,
                            node: usize::MAX,
                        },
                    );
                    bindings.push(written.iter().position(|n| n.span == name.span));
                } else {
                    bindings.push(None);
                }
            }
            scopes.push(scope);
            arms.push(crate::enums::ArmPlan {
                variant: pattern.variant,
                bindings,
                scope: 0,
            });
        }
        let mut known = Vec::new();
        for (arm, scope) in m.arms.iter().zip(&scopes) {
            let local = |n: &crate::ast::Name| {
                scope
                    .get(&n.text)
                    .copied()
                    .map(Ok)
                    .unwrap_or_else(|| resolve(n))
            };
            let crate::ast::MatchBody::Expression(e) = &arm.body else {
                return Err(error(arm.span, "required match needs expression arms"));
            };
            if let Some(ty) = established(e, &local, world)? {
                known.push(ty);
            }
        }
        let mut result = context.or_else(|| {
            known
                .iter()
                .copied()
                .find(|to| known.iter().all(|from| from == to || from.widens_to(*to)))
        });
        if result.is_none() && !known.is_empty() {
            return Err(error(m.span, "incompatible match result types"));
        }
        for (arm, scope) in m.arms.iter().zip(&scopes) {
            let local = |n: &crate::ast::Name| {
                scope
                    .get(&n.text)
                    .copied()
                    .map(Ok)
                    .unwrap_or_else(|| resolve(n))
            };
            let crate::ast::MatchBody::Expression(e) = &arm.body else {
                unreachable!()
            };
            let actual = visit(e, result, info, &local, world, selections)?;
            adapt(e, actual, *result.get_or_insert(actual), info)?;
        }
        info.matches.insert(
            m.span,
            crate::enums::MatchPlan {
                nominal,
                consuming: false,
                cases,
                arms,
            },
        );
        Ok(result.unwrap_or(Type::Unit))
    }
    fn visit(
        e: &Expr,
        context: Option<Type>,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
        world: &mut Typing<'_>,
        selections: &mut HashMap<Span, usize>,
    ) -> Result<Type, Diagnostic> {
        let ty = match &e.kind {
            ExprKind::Match(m) => match_value(m, context, info, resolve, world, selections),
            ExprKind::Construct { .. } | ExprKind::Array(_) | ExprKind::Repeat { .. } => {
                aggregate(e, context, info, resolve, world, selections)
            }
            ExprKind::Convert { .. } => conversion(e, info, resolve, world, selections),
            ExprKind::Binary { op, .. } if semantic::shift_operation(*op) => {
                shift_expression(e, context, info, resolve, world, selections)
            }
            ExprKind::Field { .. } => projection(e, info, resolve, world, selections),
            ExprKind::Unary { .. } => {
                unary_expression(e, context, info, resolve, world, selections)
            }
            ExprKind::Binary { .. } => {
                binary_expression(e, context, info, resolve, world, selections)
            }
            _ => primitive(e, context, info, resolve, world, selections),
        }?;
        info.expressions
            .push(semantic::ExpressionType { span: e.span, ty });
        Ok(ty)
    }
    let mut info = semantic::FunctionSemantics::default();
    let ty = visit(expr, context, &mut info, resolve, world, selections)?;
    if let Some(context) = context {
        adapt(expr, ty, context, &mut info)?;
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Span = Span { start: 0, end: 1 };
    fn expr(text: &str) -> Expr {
        let p = crate::parser::parse(&format!("fn f()->i32{{return {text};}}")).unwrap();
        let crate::ast::StatementKind::Return(Some(e)) = p.functions[0].body[0].kind.clone() else {
            panic!()
        };
        e
    }
    fn eval(text: &str, ty: Option<Type>) -> Result<ConstValue, Diagnostic> {
        evaluate(&expr(text), ty, &mut Budget::default())
    }
    #[test]
    fn iterative_projection_preserves_group_visits_selection_and_widening() {
        let checked = crate::semantic::check(
            crate::parser::parse("struct S{x:[i32;2]}const C:S=S{x:[20,22]};").unwrap(),
        )
        .unwrap();
        for groups in 0..=3 {
            let e = expr(&format!(
                "{}C.x{}[1]",
                "(".repeat(groups),
                ")".repeat(groups)
            ));
            let mut budget = Budget::default();
            let mut arena = checked.constant_arena.clone();
            let mut world = Context {
                defaults: &checked.defaults,
                types: Types {
                    structs: &checked.structs,
                    arrays: &checked.arrays,
                },
                caps: &checked.capabilities,
                arena: &mut arena,
            };
            let value = evaluate_in(
                &e,
                Some(Type::I64),
                &mut budget,
                &|name| {
                    assert_eq!(name.text, "C");
                    Ok(checked.constants[0].value)
                },
                &mut world,
            )
            .unwrap();
            assert_eq!(value, ConstValue::I64(22));
            // Full static tree, independent required index validation/execution,
            // then selected execution. Each added group pays both visits.
            assert_eq!(budget.work, 9 + 2 * groups);
        }
    }
    #[test]
    fn required_typing_and_short_circuit_use_ordinary_semantics() {
        assert_eq!(eval("(2-4)+6", None).unwrap(), ConstValue::I32(4));
        assert!(
            eval("(2147483647+1)-1", None)
                .unwrap_err()
                .message
                .contains("overflow")
        );
        assert_eq!(eval("-2147483648 % -1", None).unwrap(), ConstValue::I32(0));
        assert!(
            eval("-2147483648 / -1", None)
                .unwrap_err()
                .message
                .contains("overflow")
        );
        assert!(
            eval("--2147483648", None)
                .unwrap_err()
                .message
                .contains("negation overflow")
        );
        assert!(
            eval("2147483648", None)
                .unwrap_err()
                .message
                .contains("out of range")
        );
        assert_eq!(
            eval("false && (1/0==0)", None).unwrap(),
            ConstValue::Bool(false)
        );
        assert_eq!(
            eval("true || (1%0==0)", None).unwrap(),
            ConstValue::Bool(true)
        );
        assert!(
            eval("true && (1/0==0)", None)
                .unwrap_err()
                .message
                .contains("division by zero")
        );
        assert!(eval("false && 1", None).is_err());
        assert!(
            eval("false && unknown()", None)
                .unwrap_err()
                .message
                .contains("function calls")
        );
        assert!(
            required_integer(&expr("false && (1/0==0)"), &mut Budget::default())
                .unwrap_err()
                .message
                .contains("integer result")
        );
        assert!(
            required_integer(&expr("1-2"), &mut Budget::default())
                .unwrap_err()
                .message
                .contains("negative final")
        );
        assert_eq!(
            eval("9223372036854775807", Some(Type::I64)).unwrap(),
            ConstValue::I64(i64::MAX)
        );
        assert_eq!(
            eval("18446744073709551615", Some(Type::U64)).unwrap(),
            ConstValue::U64(u64::MAX)
        );
        assert_eq!(
            eval("4294967295", Some(Type::U32)).unwrap(),
            ConstValue::U32(u32::MAX)
        );
    }
    #[test]
    fn fixed_width_operations_cover_every_integer_representation() {
        use BinaryOp::*;
        for ty in [
            Type::I8,
            Type::U8,
            Type::I16,
            Type::U16,
            Type::I32,
            Type::I64,
            Type::U32,
            Type::U64,
        ] {
            let n = |x| ConstValue::integer(x, ty, S).unwrap();
            for (op, expected) in [
                (Add, 10),
                (Subtract, 4),
                (Multiply, 21),
                (Divide, 2),
                (Remainder, 1),
            ] {
                assert_eq!(binary(op, n(7), n(3), S).unwrap(), n(expected));
            }
            for (op, expected) in [
                (Equal, false),
                (NotEqual, true),
                (Less, false),
                (LessEqual, false),
                (Greater, true),
                (GreaterEqual, true),
            ] {
                assert_eq!(
                    binary(op, n(7), n(3), S).unwrap(),
                    ConstValue::Bool(expected)
                );
                if matches!(op, Equal | LessEqual | GreaterEqual) {
                    assert_eq!(binary(op, n(3), n(3), S).unwrap(), ConstValue::Bool(true));
                }
            }
            for op in [Divide, Remainder] {
                assert!(
                    binary(op, n(7), n(0), S)
                        .unwrap_err()
                        .message
                        .contains("by zero")
                );
            }
            let max = ty.integer().unwrap().max();
            assert!(binary(Add, n(max), n(1), S).is_err());
            assert!(binary(Multiply, n(max), n(2), S).is_err());
            if ty.signed() {
                let min = -max - 1;
                assert_eq!(binary(Divide, n(-7), n(3), S).unwrap(), n(-2));
                assert_eq!(binary(Remainder, n(-7), n(3), S).unwrap(), n(-1));
                assert_eq!(binary(Remainder, n(min), n(-1), S).unwrap(), n(0));
                assert!(binary(Divide, n(min), n(-1), S).is_err());
                assert!(binary(Subtract, n(min), n(1), S).is_err());
                assert!(unary(UnaryOp::Negate, n(min), S).is_err());
                assert_eq!(unary(UnaryOp::Negate, n(-7), S).unwrap(), n(7));
            } else {
                assert!(
                    binary(Subtract, n(0), n(1), S)
                        .unwrap_err()
                        .message
                        .contains("underflow")
                );
            }
        }
        assert_eq!(
            ConstValue::U32(u32::MAX).widen(Type::I64, S).unwrap(),
            ConstValue::I64(i64::from(u32::MAX))
        );
        assert_eq!(
            semantic::merge(Some(Type::U32), Some(Type::I64), S).unwrap(),
            Some(Type::I64)
        );
        assert!(semantic::merge(Some(Type::I64), Some(Type::U64), S).is_err());
        assert!(binary(Add, ConstValue::I32(1), ConstValue::U64(1), S).is_err());
        assert_eq!(
            unary(UnaryOp::Not, ConstValue::Bool(true), S).unwrap(),
            ConstValue::Bool(false)
        );
        for op in [Equal, NotEqual, ShortCircuitAnd, ShortCircuitOr] {
            assert!(binary(op, ConstValue::Bool(true), ConstValue::Bool(false), S).is_ok());
        }
    }
    #[test]
    fn typed_intermediates_are_evaluated_before_lossless_widening() {
        // Wider and mixed typed operands are not expressible in required source
        // contexts yet. These typed fixtures mirror the native widening test.
        for (from, to, literal, expected) in [
            (
                Type::I32,
                Type::I64,
                "2147483647",
                ConstValue::I64(2147483648),
            ),
            (
                Type::U32,
                Type::I64,
                "4294967295",
                ConstValue::I64(4294967296),
            ),
            (
                Type::U32,
                Type::U64,
                "4294967295",
                ConstValue::U64(4294967296),
            ),
        ] {
            let e = expr(&format!("{literal}+1"));
            let ExprKind::Binary { left, right, .. } = &e.kind else {
                panic!()
            };
            let types = HashMap::from([(e.span, to), (left.span, from), (right.span, to)]);
            let mut budget = Budget::default();
            let mut evaluator = Evaluator {
                required_patterns: HashMap::new(),
                matches: HashMap::new(),
                bindings: Vec::new(),
                variants: HashMap::new(),
                constructions: HashMap::new(),
                resolve: &unresolved,
                arena: &mut ValueArena::default(),
                selections: HashMap::new(),
                types,
                widenings: HashMap::from([(left.span, to)]),
                budget: &mut budget,
                steps: 0,
            };
            assert_eq!(evaluator.expression(&e).unwrap(), expected);
        }
        let e = expr("(2147483647+1)+0");
        let mut types: HashMap<_, _> = type_check(&e, None, &unresolved)
            .unwrap()
            .expressions
            .into_iter()
            .map(|e| (e.span, e.ty))
            .collect();
        let ExprKind::Binary { left, right, .. } = &e.kind else {
            panic!()
        };
        types.insert(e.span, Type::I64);
        types.insert(right.span, Type::I64);
        let mut budget = Budget::default();
        let mut evaluator = Evaluator {
            required_patterns: HashMap::new(),
            matches: HashMap::new(),
            bindings: Vec::new(),
            variants: HashMap::new(),
            constructions: HashMap::new(),
            resolve: &unresolved,
            arena: &mut ValueArena::default(),
            selections: HashMap::new(),
            types,
            widenings: HashMap::from([(left.span, Type::I64)]),
            budget: &mut budget,
            steps: 0,
        };
        assert!(
            evaluator
                .expression(&e)
                .unwrap_err()
                .message
                .contains("addition overflow")
        );
    }
    #[test]
    fn shifts_charge_both_static_and_executed_nodes() {
        let e = expr("0x15<<1");
        let mut budget = Budget {
            work: MAX_WORK - 6,
            ..Budget::default()
        };
        assert_eq!(
            evaluate(&e, None, &mut budget).unwrap(),
            ConstValue::I32(42)
        );
        assert_eq!(budget.work, MAX_WORK);
        let mut budget = Budget {
            work: MAX_WORK - 5,
            ..Budget::default()
        };
        assert!(
            evaluate(&e, None, &mut budget)
                .unwrap_err()
                .message
                .contains("cumulative")
        );
        let mut budget = Budget {
            work: usize::MAX,
            ..Budget::default()
        };
        assert!(
            evaluate(&e, None, &mut budget)
                .unwrap_err()
                .message
                .contains("cumulative")
        );
        assert_eq!(budget.work, usize::MAX);
    }
    #[test]
    fn cached_references_charge_static_and_selected_execution_work() {
        let e = expr("A+A");
        let resolve = |_: &crate::ast::Name| Ok(ConstValue::I32(21));
        let mut budget = Budget {
            work: MAX_WORK - 6,
            ..Budget::default()
        };
        assert_eq!(
            evaluate_with(&e, None, &mut budget, &resolve).unwrap(),
            ConstValue::I32(42)
        );
        assert_eq!(budget.work, MAX_WORK);
        let mut budget = Budget {
            work: MAX_WORK - 5,
            ..Budget::default()
        };
        assert!(
            evaluate_with(&e, None, &mut budget, &resolve)
                .unwrap_err()
                .message
                .contains("cumulative")
        );
        let e = expr("false && B");
        let resolve = |_: &crate::ast::Name| Ok(ConstValue::Bool(true));
        let mut budget = Budget {
            work: MAX_WORK - 5,
            ..Budget::default()
        };
        assert_eq!(
            evaluate_with(&e, None, &mut budget, &resolve).unwrap(),
            ConstValue::Bool(false)
        );
        assert_eq!(budget.work, MAX_WORK);
    }
    #[test]
    fn constant_resource_boundaries_charge_static_and_executed_work() {
        let leaf = Expr {
            kind: ExprKind::Boolean(true),
            span: S,
        };
        let mut deep = leaf.clone();
        for _ in 1..MAX_DEPTH {
            deep = Expr {
                kind: ExprKind::Group(Box::new(deep)),
                span: S,
            };
        }
        assert!(evaluate(&deep, None, &mut Budget::default()).is_ok());
        deep = Expr {
            kind: ExprKind::Group(Box::new(deep)),
            span: S,
        };
        assert!(
            evaluate(&deep, None, &mut Budget::default())
                .unwrap_err()
                .message
                .contains("depth")
        );
        let mut tree = leaf.clone();
        for _ in 0..11 {
            tree = Expr {
                kind: ExprKind::Binary {
                    op: BinaryOp::ShortCircuitOr,
                    left: Box::new(tree.clone()),
                    right: Box::new(tree),
                },
                span: S,
            };
        }
        let mut budget = Budget::default();
        assert!(evaluate(&tree, None, &mut budget).is_ok());
        assert!(budget.work >= 4095);
        tree = Expr {
            kind: ExprKind::Group(Box::new(tree)),
            span: S,
        };
        assert!(evaluate(&tree, None, &mut Budget::default()).is_ok());
        tree = Expr {
            kind: ExprKind::Group(Box::new(tree)),
            span: S,
        };
        assert!(
            evaluate(&tree, None, &mut Budget::default())
                .unwrap_err()
                .message
                .contains("node limit")
        );
        let mut budget = Budget {
            work: MAX_WORK - 2,
            ..Budget::default()
        };
        assert!(evaluate(&leaf, None, &mut budget).is_ok());
        assert!(
            evaluate(&leaf, None, &mut budget)
                .unwrap_err()
                .message
                .contains("cumulative")
        );
        let mut budget = Budget {
            work: usize::MAX,
            ..Budget::default()
        };
        assert!(budget.charge(S).is_err());
        let mut budget = Budget::default();
        let mut evaluator = Evaluator {
            required_patterns: HashMap::new(),
            matches: HashMap::new(),
            bindings: Vec::new(),
            variants: HashMap::new(),
            constructions: HashMap::new(),
            resolve: &unresolved,
            arena: &mut ValueArena::default(),
            selections: HashMap::new(),
            types: HashMap::new(),
            widenings: HashMap::new(),
            budget: &mut budget,
            steps: MAX_STEPS - 1,
        };
        assert!(evaluator.step(S).is_ok());
        assert!(
            evaluator
                .step(S)
                .unwrap_err()
                .message
                .contains("step limit")
        );
    }
}
