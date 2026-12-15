//! Required primitive evaluation, separate from ordinary runtime expressions.
use crate::{
    ast::{BinaryOp, Expr, ExprKind, UnaryOp},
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
    I32(i32),
    I64(i64),
    U32(u32),
    U64(u64),
    Bool(bool),
}
impl ConstValue {
    pub fn ty(self) -> Type {
        match self {
            Self::I32(_) => Type::I32,
            Self::I64(_) => Type::I64,
            Self::U32(_) => Type::U32,
            Self::U64(_) => Type::U64,
            Self::Bool(_) => Type::Bool,
        }
    }
    pub(crate) fn ir_constant(self) -> crate::ir::Constant {
        match self {
            Self::Bool(b) => crate::ir::Constant::Boolean(b),
            _ => crate::ir::Constant::Integer(self.magnitude(Span::new(0, 0)).expect("integer")),
        }
    }

    fn integer(n: i128, ty: Type, span: Span) -> Result<Self, Diagnostic> {
        let bad = || error(span, "constant integer is out of range for its type");
        Ok(match ty {
            Type::I32 => Self::I32(i32::try_from(n).map_err(|_| bad())?),
            Type::I64 => Self::I64(i64::try_from(n).map_err(|_| bad())?),
            Type::U32 => Self::U32(u32::try_from(n).map_err(|_| bad())?),
            Type::U64 => Self::U64(u64::try_from(n).map_err(|_| bad())?),
            _ => return Err(error(span, "constant integer type required")),
        })
    }
    fn magnitude(self, span: Span) -> Result<i128, Diagnostic> {
        Ok(match self {
            Self::I32(n) => i128::from(n),
            Self::I64(n) => i128::from(n),
            Self::U32(n) => i128::from(n),
            Self::U64(n) => i128::from(n),
            Self::Bool(_) => {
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
            ExprKind::Integer(_) | ExprKind::Boolean(_) => {}
            ExprKind::Group(e) | ExprKind::Unary { operand: e, .. } => pending.push((e, depth + 1)),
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
            _ => {
                return Err(error(
                    e.span,
                    "unsupported required constant expression (including binding-dependent length queries)",
                ));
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
    validate(expr, budget)?;
    let info = type_check(expr, context, resolve)?;
    let types: HashMap<_, _> = info.expressions.iter().map(|e| (e.span, e.ty)).collect();
    let widenings: HashMap<_, _> = info.widenings.iter().map(|w| (w.span, w.to)).collect();
    Evaluator {
        resolve,
        types,
        widenings,
        budget,
        steps: 0,
    }
    .expression(expr)
}
#[cfg(test)]
pub(crate) fn required_integer(expr: &Expr, budget: &mut Budget) -> Result<usize, Diagnostic> {
    required_integer_with(expr, budget, &unresolved)
}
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
    resolve: &'a dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
    types: HashMap<Span, Type>,
    widenings: HashMap<Span, Type>,
    budget: &'a mut Budget,
    steps: usize,
}
impl Evaluator<'_> {
    fn step(&mut self, span: Span) -> Result<(), Diagnostic> {
        self.steps = self
            .steps
            .checked_add(1)
            .filter(|n| *n <= MAX_STEPS)
            .ok_or_else(|| error(span, "constant evaluation step limit exceeded (4096)"))?;
        self.budget.charge(span)
    }
    fn expression(&mut self, e: &Expr) -> Result<ConstValue, Diagnostic> {
        self.step(e.span)?;
        let value = match &e.kind {
            ExprKind::Integer(n) => ConstValue::integer(
                n.parse()
                    .map_err(|_| error(e.span, "invalid constant integer literal"))?,
                self.types[&e.span],
                e.span,
            )?,
            ExprKind::Boolean(b) => ConstValue::Bool(*b),
            ExprKind::Name(name) => (self.resolve)(name)?,
            ExprKind::Group(inner) => self.expression(inner)?,
            ExprKind::Unary {
                op: UnaryOp::Negate,
                operand,
            } if matches!(operand.kind, ExprKind::Integer(_)) => {
                self.step(operand.span)?;
                let ExprKind::Integer(n) = &operand.kind else {
                    unreachable!()
                };
                let n = n
                    .parse::<i128>()
                    .map_err(|_| error(e.span, "invalid constant integer literal"))?;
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
        (UnaryOp::Complement, ConstValue::I32(a)) => ConstValue::I32(!a),
        (UnaryOp::Complement, ConstValue::I64(a)) => ConstValue::I64(!a),
        (UnaryOp::Complement, ConstValue::U32(a)) => ConstValue::U32(!a),
        (UnaryOp::Complement, ConstValue::U64(a)) => ConstValue::U64(!a),
        (UnaryOp::Not, ConstValue::Bool(a)) => ConstValue::Bool(!a),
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
fn type_check(
    expr: &Expr,
    context: Option<Type>,
    resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
) -> Result<semantic::FunctionSemantics, Diagnostic> {
    fn established(
        e: &Expr,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
    ) -> Result<Option<Type>, Diagnostic> {
        Ok(match &e.kind {
            ExprKind::Integer(_) => None,
            ExprKind::Name(name) => Some(resolve(name)?.ty()),
            ExprKind::Boolean(_)
            | ExprKind::Unary {
                op: UnaryOp::Not, ..
            } => Some(Type::Bool),
            ExprKind::Group(e) | ExprKind::Unary { operand: e, .. } => established(e, resolve)?,
            ExprKind::Binary { op, left, right } if semantic::integer_operation(*op) => {
                semantic::established_operands(
                    *op,
                    established(left, resolve)?,
                    established(right, resolve)?,
                    e.span,
                )?
            }
            ExprKind::Binary { .. } => Some(Type::Bool),
            _ => unreachable!("validated eligibility"),
        })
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
    fn visit(
        e: &Expr,
        context: Option<Type>,
        info: &mut semantic::FunctionSemantics,
        resolve: &dyn Fn(&crate::ast::Name) -> Result<ConstValue, Diagnostic>,
    ) -> Result<Type, Diagnostic> {
        let ty = match &e.kind {
            ExprKind::Integer(n) => {
                let ty = context.filter(|t| t.is_integer()).unwrap_or(Type::I32);
                semantic::literal(n, false, ty, e.span)?;
                ty
            }
            ExprKind::Boolean(_) => Type::Bool,
            ExprKind::Name(name) => resolve(name)?.ty(),
            ExprKind::Group(inner) => visit(inner, context, info, resolve)?,
            ExprKind::Unary {
                op: UnaryOp::Not,
                operand,
            } => {
                let t = visit(operand, Some(Type::Bool), info, resolve)?;
                adapt(operand, t, Type::Bool, info)?;
                Type::Bool
            }
            ExprKind::Unary {
                op: UnaryOp::Complement,
                operand,
            } => {
                let ty = established(operand, resolve)?
                    .or(context.filter(|t| t.is_integer()))
                    .unwrap_or(Type::I32);
                if !ty.is_integer() {
                    return Err(error(e.span, "bitwise complement requires an integer"));
                }
                let t = visit(operand, Some(ty), info, resolve)?;
                adapt(operand, t, ty, info)?;
                ty
            }
            ExprKind::Unary {
                op: UnaryOp::Negate,
                operand,
            } => {
                let ty = established(operand, resolve)?
                    .or(context.filter(|t| t.is_integer()))
                    .unwrap_or(Type::I32);
                if !matches!(ty, Type::I32 | Type::I64) {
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
                    let t = visit(operand, Some(ty), info, resolve)?;
                    adapt(operand, t, ty, info)?;
                }
                ty
            }
            ExprKind::Binary { op, left, right } => {
                let logical = matches!(op, BinaryOp::ShortCircuitAnd | BinaryOp::ShortCircuitOr);
                let operand = if logical {
                    Type::Bool
                } else {
                    semantic::primitive_operand_type(
                        *op,
                        established(left, resolve)?,
                        established(right, resolve)?,
                        context,
                        e.span,
                    )?
                };
                let a = visit(left, Some(operand), info, resolve)?;
                let b = visit(right, Some(operand), info, resolve)?;
                adapt(left, a, operand, info)?;
                adapt(right, b, operand, info)?;
                if semantic::integer_operation(*op) {
                    operand
                } else {
                    Type::Bool
                }
            }
            _ => unreachable!("validated eligibility"),
        };
        info.expressions
            .push(semantic::ExpressionType { span: e.span, ty });
        Ok(ty)
    }
    let mut info = semantic::FunctionSemantics::default();
    let ty = visit(expr, context, &mut info, resolve)?;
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
        for ty in [Type::I32, Type::I64, Type::U32, Type::U64] {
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
            let max = match ty {
                Type::I32 => i128::from(i32::MAX),
                Type::I64 => i128::from(i64::MAX),
                Type::U32 => i128::from(u32::MAX),
                _ => i128::from(u64::MAX),
            };
            assert!(binary(Add, n(max), n(1), S).is_err());
            assert!(binary(Multiply, n(max), n(2), S).is_err());
            if matches!(ty, Type::I32 | Type::I64) {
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
                resolve: &unresolved,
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
            resolve: &unresolved,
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
    fn cached_references_charge_static_and_selected_execution_work() {
        let e = expr("A+A");
        let resolve = |_: &crate::ast::Name| Ok(ConstValue::I32(21));
        let mut budget = Budget { work: MAX_WORK - 6 };
        assert_eq!(
            evaluate_with(&e, None, &mut budget, &resolve).unwrap(),
            ConstValue::I32(42)
        );
        assert_eq!(budget.work, MAX_WORK);
        let mut budget = Budget { work: MAX_WORK - 5 };
        assert!(
            evaluate_with(&e, None, &mut budget, &resolve)
                .unwrap_err()
                .message
                .contains("cumulative")
        );
        let e = expr("false && B");
        let resolve = |_: &crate::ast::Name| Ok(ConstValue::Bool(true));
        let mut budget = Budget { work: MAX_WORK - 5 };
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
        let mut budget = Budget { work: MAX_WORK - 2 };
        assert!(evaluate(&leaf, None, &mut budget).is_ok());
        assert!(
            evaluate(&leaf, None, &mut budget)
                .unwrap_err()
                .message
                .contains("cumulative")
        );
        let mut budget = Budget { work: usize::MAX };
        assert!(budget.charge(S).is_err());
        let mut budget = Budget::default();
        let mut evaluator = Evaluator {
            resolve: &unresolved,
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
