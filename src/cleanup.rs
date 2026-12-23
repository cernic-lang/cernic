//! Elaborate converged ownership facts into backend-independent cleanup effects.
use crate::{
    binding_analysis::{self, INITIALIZED, PROTECTION, needs_drop},
    ir::*,
    ir_validation::ValidationError,
    lowering::{InstructionBudget, LoweringError},
};

pub(crate) fn elaborate(
    mut program: Program,
    mut budget: InstructionBudget,
) -> Result<Program, LoweringError> {
    let capabilities = crate::aggregate::Capabilities::derive(program.types())
        .map_err(|(_, message)| ValidationError(message))?;
    for f in &mut program.functions {
        let facts = binding_analysis::analyze(f, None).map_err(|e| ValidationError(e.message))?;
        // Reserve before allocating replacement instruction lists. Source checking
        // uses this same preflight without constructing the elaborated IR.
        reserve(f, &capabilities, &facts, &mut budget)?;
        let order = cleanup_order(f);
        for bid in 0..f.blocks.len() {
            if !facts.reachable[bid] {
                continue;
            }
            let mut state = facts.inputs[bid].clone();
            let mut instructions = Vec::new();
            for i in &f.blocks[bid].instructions {
                if let InstructionKind::ExitScope(scope) = i.kind {
                    append_cleanup(
                        f,
                        &order,
                        &capabilities,
                        &state,
                        scope,
                        i.span,
                        &mut instructions,
                    );
                }
                let mut lowered = i.clone();
                if let InstructionKind::Store { place, value } = i.kind
                    && needs_drop(f.places[place.0].ty, &capabilities)
                {
                    lowered.kind = if state[place.0] & INITIALIZED == 0 {
                        InstructionKind::Initialize { place, value }
                    } else {
                        InstructionKind::Replace {
                            place,
                            value,
                            conditional: state[place.0] & !PROTECTION != INITIALIZED,
                        }
                    };
                }
                instructions.push(lowered);
                binding_analysis::transfer(f, i, &mut state);
            }
            let term = f.blocks[bid].terminator.as_ref().unwrap();
            if matches!(term.kind, TerminatorKind::Return(_)) {
                append_cleanup(
                    f,
                    &order,
                    &capabilities,
                    &state,
                    0,
                    term.span,
                    &mut instructions,
                );
            }
            f.blocks[bid].instructions = instructions;
        }
    }
    debug_assert_eq!(
        program
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .map(|b| b.instructions.len())
            .sum::<usize>(),
        budget.emitted
    );
    Ok(program)
}
fn append_cleanup(
    f: &Function,
    order: &[usize],
    structs: &crate::aggregate::Capabilities,
    state: &[u8],
    scope: usize,
    span: crate::source::Span,
    instructions: &mut Vec<Instruction>,
) {
    for id in cleanup_places(f, order, structs, state, scope) {
        let kind = if state[id] & !PROTECTION == INITIALIZED {
            InstructionKind::Cleanup(PlaceId(id))
        } else {
            InstructionKind::CleanupIf(PlaceId(id))
        };
        instructions.push(Instruction {
            kind,
            result: None,
            scope,
            span,
        });
    }
}

fn cleanup_order(f: &Function) -> Vec<usize> {
    let mut order: Vec<_> = (0..f.places.len()).collect();
    order.sort_by_key(|id| std::cmp::Reverse(binding_analysis::cleanup_order(f, *id)));
    order
}
fn cleanup_places<'a>(
    f: &'a Function,
    order: &'a [usize],
    capabilities: &'a crate::aggregate::Capabilities,
    state: &'a [u8],
    scope: usize,
) -> impl Iterator<Item = usize> + 'a {
    order.iter().copied().filter(move |&id| {
        let p = &f.places[id];
        p.scope == scope
            && p.kind != PlaceKind::Receiver
            && needs_drop(p.ty, capabilities)
            && state[id] & INITIALIZED != 0
    })
}
pub(crate) fn reserve(
    f: &Function,
    capabilities: &crate::aggregate::Capabilities,
    facts: &binding_analysis::Analysis,
    budget: &mut InstructionBudget,
) -> Result<(), LoweringError> {
    let order = cleanup_order(f);
    for (bid, block) in f.blocks.iter().enumerate() {
        if !facts.reachable[bid] {
            continue;
        }
        let mut state = facts.inputs[bid].clone();
        for instruction in &block.instructions {
            if let InstructionKind::ExitScope(scope) = instruction.kind {
                for _ in cleanup_places(f, &order, capabilities, &state, scope) {
                    budget.charge(instruction.span)?;
                }
            }
            binding_analysis::transfer(f, instruction, &mut state);
        }
        let term = block.terminator.as_ref().unwrap();
        if matches!(term.kind, TerminatorKind::Return(_)) {
            for _ in cleanup_places(f, &order, capabilities, &state, 0) {
                budget.charge(term.span)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        lowering::{MAX_GENERATED_INSTRUCTIONS, lower_raw},
        parser, semantic,
    };
    const SOURCE: &str = "struct R{u:unit}drop R(self){}struct S{a:R,b:R}fn consume(r:R)->i32{return 42;}fn f(flag:bool)->i32{let s:S=S{a:R{u:()},b:R{u:()}};let z:[i32;0]=[consume(R{u:()});0];{let r:R=R{u:()};if flag{return 42;}}return 42;}fn g()->unit{let r:R=R{u:()};return;}";
    fn raw() -> (Program, InstructionBudget) {
        lower_raw(&semantic::check(parser::parse(SOURCE).unwrap()).unwrap()).unwrap()
    }
    fn reserve_all(program: &Program, budget: &mut InstructionBudget) -> Result<(), LoweringError> {
        let caps = crate::aggregate::Capabilities::derive(program.types()).unwrap();
        for f in &program.functions {
            reserve(
                f,
                &caps,
                &binding_analysis::analyze(f, None).unwrap(),
                budget,
            )?;
        }
        Ok(())
    }
    fn count(program: &Program) -> usize {
        program
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .map(|b| b.instructions.len())
            .sum()
    }
    #[test]
    fn cleanup_reservation_matches_retained_ir_including_scopes_and_validation_arms() {
        let (program, mut budget) = raw();
        let raw_count = count(&program);
        assert_eq!(budget.emitted, raw_count);
        reserve_all(&program, &mut budget).unwrap();
        assert!(budget.emitted > raw_count);
        let expanded = elaborate(
            program,
            InstructionBudget {
                emitted: raw_count,
                ..InstructionBudget::default()
            },
        )
        .unwrap();
        assert_eq!(count(&expanded), budget.emitted);
        assert!(count(&expanded) <= MAX_GENERATED_INSTRUCTIONS);
        ValidatedProgram::new(expanded).unwrap();
    }
    #[test]
    fn cleanup_reservation_shares_exact_remaining_budget_across_functions() {
        let (program, _) = raw();
        let mut cleanup = InstructionBudget::default();
        reserve_all(&program, &mut cleanup).unwrap();
        let mut exact = InstructionBudget {
            emitted: MAX_GENERATED_INSTRUCTIONS - cleanup.emitted,
            ..InstructionBudget::default()
        };
        reserve_all(&program, &mut exact).unwrap();
        assert_eq!(exact.emitted, MAX_GENERATED_INSTRUCTIONS);
        let mut exceeded = InstructionBudget {
            emitted: MAX_GENERATED_INSTRUCTIONS - cleanup.emitted + 1,
            ..InstructionBudget::default()
        };
        let error = reserve_all(&program, &mut exceeded)
            .unwrap_err()
            .diagnostic();
        assert!(
            error
                .message
                .contains("generated IR instruction resource limit exceeded (262144)")
        );
        assert!(error.span.start >= SOURCE.find("fn g").unwrap());
        assert_eq!(exceeded.emitted, MAX_GENERATED_INSTRUCTIONS);
        let error = elaborate(
            program,
            InstructionBudget {
                emitted: MAX_GENERATED_INSTRUCTIONS,
                ..InstructionBudget::default()
            },
        )
        .unwrap_err()
        .diagnostic();
        assert!(
            error
                .message
                .contains("generated IR instruction resource limit")
        );
    }
    #[test]
    fn instruction_accounting_checks_limit_and_arithmetic_before_increment() {
        let span = crate::source::Span::new(3, 7);
        let mut budget = InstructionBudget {
            emitted: MAX_GENERATED_INSTRUCTIONS - 1,
            ..InstructionBudget::default()
        };
        budget.charge(span).unwrap();
        assert_eq!(budget.emitted, MAX_GENERATED_INSTRUCTIONS);
        let error = budget.charge(span).unwrap_err().diagnostic();
        assert_eq!(error.span, span);
        assert_eq!(budget.emitted, MAX_GENERATED_INSTRUCTIONS);
        budget.emitted = usize::MAX;
        assert!(
            budget
                .charge(span)
                .unwrap_err()
                .diagnostic()
                .message
                .contains("generated IR instruction resource limit")
        );
        assert_eq!(budget.emitted, usize::MAX);
    }
}
