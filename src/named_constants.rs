//! Bounded conservative dependencies and one cached value per declaration.
use crate::{
    ast::*,
    const_eval::{self, Budget, ConstValue},
    diagnostics::{Diagnostic, Phase},
    semantic::{Resolution, Type},
    source::Span,
};
use std::collections::HashMap;
pub(crate) const MAX_DECLARATIONS: usize = 4096;
pub(crate) const MAX_EDGES: usize = 16384;
#[derive(Debug, Clone)]
pub struct NamedConstant {
    pub name: String,
    pub ty: Type,
    pub value: ConstValue,
    pub declaration: Span,
}
fn error(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Phase::Semantic, span, message)
}
pub(crate) fn constant_id(n: &Name, uses: &HashMap<Span, Resolution>) -> Result<usize, Diagnostic> {
    match uses.get(&n.span) {
        Some(Resolution::Constant(id)) => Ok(*id),
        Some(Resolution::Local(_)) => Err(error(
            n.span,
            format!(
                "runtime-dependent binding '{}' is ineligible in required constants",
                n.text
            ),
        )),
        Some(Resolution::Function(_)) => Err(error(
            n.span,
            format!(
                "function identity '{}' is not a primitive constant value",
                n.text
            ),
        )),
        _ => Err(error(
            n.span,
            format!("runtime-dependent or unresolved constant name '{}'", n.text),
        )),
    }
}
pub(crate) fn evaluate(
    p: &Program,
    uses: &HashMap<Span, Resolution>,
    budget: &mut Budget,
) -> Result<Vec<NamedConstant>, Diagnostic> {
    let declarations = &p.constants;
    if declarations.len() > MAX_DECLARATIONS {
        return Err(error(
            Span::new(0, 0),
            "constant declaration resource limit exceeded (4096)",
        ));
    }
    let mut types = Vec::new();
    let mut edges = Vec::new();
    let mut count = 0usize;
    for c in declarations {
        budget.charge(c.span)?;
        let ty = match &c.ty.kind {
            TypeAnnotationKind::Named(n) => match n.text.as_str() {
                "i32" => Type::I32,
                "i64" => Type::I64,
                "u32" => Type::U32,
                "u64" => Type::U64,
                "bool" => Type::Bool,
                _ => {
                    return Err(error(
                        c.ty.span,
                        "named constants currently require i32, i64, u32, u64 or bool",
                    ));
                }
            },
            _ => {
                return Err(error(
                    c.ty.span,
                    "named constants currently require a supported primitive type",
                ));
            }
        };
        types.push(ty);
    }
    for c in declarations {
        let names = const_eval::validate(&c.value, budget)?;
        let mut dependencies = Vec::new();
        for name in names {
            budget.charge(name.span)?;
            count = count
                .checked_add(1)
                .filter(|n| *n <= MAX_EDGES)
                .ok_or_else(|| {
                    error(
                        name.span,
                        "constant dependency edge resource limit exceeded (16384)",
                    )
                })?;
            dependencies.push(constant_id(name, uses)?);
        }
        edges.push(dependencies);
    }
    // Iterative three-colour DFS validates all edges, including skipped branches,
    // before executing any initializer. Each node is completed exactly once.
    let mut state = vec![0u8; declarations.len()];
    let mut order = Vec::new();
    for root in 0..declarations.len() {
        budget.charge(declarations[root].span)?;
        if state[root] != 0 {
            continue;
        }
        let mut stack = vec![(root, 0usize)];
        state[root] = 1;
        while let Some((id, next)) = stack.last_mut() {
            budget.charge(declarations[*id].span)?;
            if let Some(&dependency) = edges[*id].get(*next) {
                *next += 1;
                match state[dependency] {
                    0 => {
                        state[dependency] = 1;
                        stack.push((dependency, 0));
                    }
                    1 => {
                        let start = stack
                            .iter()
                            .position(|(id, _)| *id == dependency)
                            .expect("active dependency");
                        let mut names: Vec<_> = stack[start..]
                            .iter()
                            .take(16)
                            .map(|(id, _)| declarations[*id].name.text.as_str())
                            .collect();
                        if stack.len() - start > 16 {
                            names.push("...");
                        }
                        names.push(&declarations[dependency].name.text);
                        return Err(error(
                            declarations[dependency].name.span,
                            format!("constant dependency cycle: {}", names.join(" -> ")),
                        ));
                    }
                    _ => {}
                }
            } else {
                let id = *id;
                state[id] = 2;
                order.push(id);
                stack.pop();
            }
        }
    }
    let mut values = vec![None; declarations.len()];
    for id in order {
        let resolve = |name: &Name| {
            let id = constant_id(name, uses)?;
            values[id].ok_or_else(|| error(name.span, "constant dependency has no evaluated value"))
        };
        values[id] = Some(const_eval::evaluate_with(
            &declarations[id].value,
            Some(types[id]),
            budget,
            &resolve,
        )?);
    }
    Ok(declarations
        .iter()
        .enumerate()
        .map(|(id, c)| NamedConstant {
            name: c.name.text.clone(),
            ty: types[id],
            value: values[id].expect("evaluated declaration"),
            declaration: c.span,
        })
        .collect())
}
