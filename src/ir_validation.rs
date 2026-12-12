//! Independent validation of raw IR, including a finite must-initialization
//! fixed point. No source AST or lowering assumptions are consulted here.
use crate::{ir::*, semantic::Type};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError(pub String);
impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ValidationError {}
fn require(ok: bool, message: &str) -> Result<(), ValidationError> {
    if ok {
        Ok(())
    } else {
        Err(ValidationError(message.into()))
    }
}

pub fn validate(program: &Program) -> Result<(), ValidationError> {
    let mut names = HashSet::new();
    for (id, function) in program.functions.iter().enumerate() {
        require(names.insert(&function.name), "duplicate function name")?;
        validate_function(program, function)
            .map_err(|e| ValidationError(format!("function #{id} ({}): {e}", function.name)))?;
    }
    Ok(())
}
fn validate_function(program: &Program, f: &Function) -> Result<(), ValidationError> {
    require(f.entry.0 < f.blocks.len(), "invalid entry block")?;
    require(!f.scopes.is_empty(), "missing function scope")?;
    for (id, scope) in f.scopes.iter().enumerate() {
        require(
            if id == 0 {
                scope.parent.is_none()
            } else {
                scope.parent.is_some_and(|p| p < id)
            },
            "invalid lexical scope parent",
        )?;
        require(scope.span.start <= scope.span.end, "invalid scope span")?;
    }
    let mut parameter_places = HashSet::new();
    for place in &f.places {
        require(place.scope < f.scopes.len(), "invalid place scope")?;
        if let PlaceKind::Parameter(i) = place.kind {
            require(
                f.parameters.get(i) == Some(&place.ty),
                "parameter place type/index mismatch",
            )?;
            require(parameter_places.insert(i), "duplicate parameter place")?;
            require(
                !place.mutable && place.scope == 0,
                "invalid parameter place metadata",
            )?;
        }
        if place.kind == PlaceKind::Internal {
            require(
                place.name.is_none(),
                "internal place exposes a source binding",
            )?;
        }
    }
    require(
        parameter_places.len() == f.parameters.len(),
        "missing parameter place",
    )?;
    let mut all_values = HashSet::new();
    let mut parameters = HashSet::new();
    for (bid, block) in f.blocks.iter().enumerate() {
        let mut values = HashMap::new();
        for instruction in &block.instructions {
            require(
                instruction.scope < f.scopes.len(),
                "invalid instruction scope",
            )?;
            require(
                instruction.span.start <= instruction.span.end,
                "invalid instruction span",
            )?;
            let value_type = |v: ValueId| {
                values.get(&v).copied().ok_or_else(|| ValidationError(format!("bb{bid}: temporary %{} is undefined, used before definition, or belongs to another block", v.0)))
            };
            let place_type = |p: PlaceId| {
                f.places
                    .get(p.0)
                    .map(|p| p.ty)
                    .ok_or_else(|| ValidationError("invalid place reference".into()))
            };
            let result = instruction.result.map(|r| r.ty);
            let expected = match &instruction.kind {
                InstructionKind::EnterScope(scope) => {
                    require(
                        *scope > 0 && *scope == instruction.scope,
                        "invalid scope entry",
                    )?;
                    None
                }
                InstructionKind::Parameter(i) => {
                    require(bid == f.entry.0, "parameter value outside entry block")?;
                    require(parameters.insert(*i), "duplicate incoming parameter value")?;
                    Some(
                        *f.parameters
                            .get(*i)
                            .ok_or_else(|| ValidationError("invalid parameter index".into()))?,
                    )
                }
                InstructionKind::Const(constant) => {
                    let ty =
                        result.ok_or_else(|| ValidationError("constant has no result".into()))?;
                    let valid = match (*constant, ty) {
                        (Constant::Integer(n), Type::I32) => i32::try_from(n).is_ok(),
                        (Constant::Integer(n), Type::I64) => i64::try_from(n).is_ok(),
                        (Constant::Integer(n), Type::U32) => u32::try_from(n).is_ok(),
                        (Constant::Integer(n), Type::U64) => u64::try_from(n).is_ok(),
                        (Constant::Boolean(_), Type::Bool) | (Constant::Unit, Type::Unit) => true,
                        _ => false,
                    };
                    require(valid, "constant is not representable in its declared type")?;
                    Some(ty)
                }
                InstructionKind::Load(p) => Some(place_type(*p)?),
                InstructionKind::Store { place, value } => {
                    require(
                        place_type(*place)? == value_type(*value)?,
                        "store type mismatch",
                    )?;
                    None
                }
                InstructionKind::Widen(v) => {
                    let from = value_type(*v)?;
                    let to = result.ok_or_else(|| ValidationError("widen has no result".into()))?;
                    require(from.widens_to(to), "invalid widening conversion")?;
                    Some(to)
                }
                InstructionKind::Unary { op, value } => {
                    let ty = value_type(*value)?;
                    require(
                        match op {
                            UnaryOp::Not => ty == Type::Bool,
                            UnaryOp::Neg => matches!(ty, Type::I32 | Type::I64),
                        },
                        "invalid unary operand type",
                    )?;
                    Some(ty)
                }
                InstructionKind::Binary { op, left, right } => {
                    let ty = value_type(*left)?;
                    require(ty == value_type(*right)?, "binary operand type mismatch")?;
                    let equality = matches!(op, BinaryOp::Eq | BinaryOp::Ne);
                    require(
                        ty.is_integer() || (equality && ty == Type::Bool),
                        "invalid binary operand type",
                    )?;
                    Some(
                        if matches!(
                            op,
                            BinaryOp::Add
                                | BinaryOp::Sub
                                | BinaryOp::Mul
                                | BinaryOp::Div
                                | BinaryOp::Rem
                        ) {
                            ty
                        } else {
                            Type::Bool
                        },
                    )
                }
                InstructionKind::Call {
                    function,
                    arguments,
                } => {
                    let callee = program
                        .functions
                        .get(function.0)
                        .ok_or_else(|| ValidationError("invalid function reference".into()))?;
                    require(
                        arguments.len() == callee.parameters.len(),
                        "call argument count mismatch",
                    )?;
                    for (arg, ty) in arguments.iter().zip(&callee.parameters) {
                        require(value_type(*arg)? == *ty, "call argument type mismatch")?;
                    }
                    Some(callee.result)
                }
            };
            require(
                result == expected,
                "instruction result type/presence mismatch",
            )?;
            if let Some(value) = instruction.result {
                require(all_values.insert(value.id), "duplicate temporary identity")?;
                values.insert(value.id, value.ty);
            }
        }
        let term = block
            .terminator
            .as_ref()
            .ok_or_else(|| ValidationError(format!("bb{bid}: missing terminator")))?;
        require(term.scope < f.scopes.len(), "invalid terminator scope")?;
        require(term.span.start <= term.span.end, "invalid terminator span")?;
        let value_type = |v: ValueId| {
            values.get(&v).copied().ok_or_else(|| {
                ValidationError("terminator uses undefined or cross-block temporary".into())
            })
        };
        match term.kind {
            TerminatorKind::Return(value) => {
                let ty = if let Some(v) = value {
                    value_type(v)?
                } else {
                    Type::Unit
                };
                require(ty == f.result, "return type mismatch")?;
            }
            TerminatorKind::Branch { condition, .. } => require(
                value_type(condition)? == Type::Bool,
                "branch condition must be bool",
            )?,
            TerminatorKind::Jump(_) => {}
        }
        for successor in term.kind.successors() {
            require(successor.0 < f.blocks.len(), "invalid successor block")?;
        }
    }
    require(
        parameters.len() == f.parameters.len(),
        "missing incoming parameter value",
    )?;
    definite_initialization(f)
}

fn definite_initialization(f: &Function) -> Result<(), ValidationError> {
    let mut reachable = vec![false; f.blocks.len()];
    let mut work = vec![f.entry.0];
    let mut predecessors = vec![Vec::new(); f.blocks.len()];
    while let Some(b) = work.pop() {
        if reachable[b] {
            continue;
        }
        reachable[b] = true;
        for successor in f.blocks[b]
            .terminator
            .as_ref()
            .expect("validated terminator")
            .kind
            .successors()
        {
            predecessors[successor.0].push(b);
            work.push(successor.0);
        }
    }
    // Greatest fixed point of intersection, with an empty entry boundary.
    // Starting non-entry blocks at top handles cycles without accepting a
    // self-justifying initialization on the first traversal.
    let mut input = vec![vec![true; f.places.len()]; f.blocks.len()];
    let mut output = input.clone();
    loop {
        let mut changed = false;
        for (b, block) in f.blocks.iter().enumerate() {
            if !reachable[b] {
                continue;
            }
            let mut state = vec![b != f.entry.0; f.places.len()];
            for &pred in &predecessors[b] {
                for (initialized, previous) in state.iter_mut().zip(&output[pred]) {
                    *initialized &= previous;
                }
            }
            input[b] = state.clone();
            for instruction in &block.instructions {
                transfer_initialization(f, instruction, &mut state);
            }
            if output[b] != state {
                output[b] = state;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for (b, block) in f.blocks.iter().enumerate() {
        if !reachable[b] {
            continue;
        }
        let mut state = input[b].clone();
        for instruction in &block.instructions {
            match instruction.kind {
                InstructionKind::Load(place) => require(
                    state[place.0],
                    &format!("bb{b}: load of uninitialized place @{}", place.0),
                )?,
                _ => transfer_initialization(f, instruction, &mut state),
            }
        }
    }
    Ok(())
}

/// Monotone gen/kill transfer over a finite set: iteration needs no cutoff.
fn transfer_initialization(f: &Function, instruction: &Instruction, state: &mut [bool]) {
    match instruction.kind {
        InstructionKind::Store { place, .. } => state[place.0] = true,
        InstructionKind::EnterScope(entered) => {
            for (place, initialized) in f.places.iter().zip(state) {
                let mut scope = Some(place.scope);
                while let Some(id) = scope {
                    if id == entered {
                        *initialized = false;
                        break;
                    }
                    scope = f.scopes[id].parent;
                }
            }
        }
        _ => {}
    }
}
