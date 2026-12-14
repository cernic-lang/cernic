//! Elaborate converged ownership facts into backend-independent cleanup effects.
use crate::{
    binding_analysis::{self, INITIALIZED, PROTECTION, needs_drop},
    ir::*,
    ir_validation::ValidationError,
};

pub(crate) fn elaborate(mut program: Program) -> Result<Program, ValidationError> {
    for f in &mut program.functions {
        let facts = binding_analysis::analyze(f, None).map_err(|e| ValidationError(e.message))?;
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
                        crate::aggregate::Types {
                            structs: &program.structs,
                            arrays: &program.arrays,
                        },
                        &state,
                        scope,
                        i.span,
                        &mut instructions,
                    );
                }
                let mut lowered = i.clone();
                if let InstructionKind::Store { place, value } = i.kind
                    && needs_drop(
                        f.places[place.0].ty,
                        crate::aggregate::Types {
                            structs: &program.structs,
                            arrays: &program.arrays,
                        },
                    )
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
                    crate::aggregate::Types {
                        structs: &program.structs,
                        arrays: &program.arrays,
                    },
                    &state,
                    0,
                    term.span,
                    &mut instructions,
                );
            }
            f.blocks[bid].instructions = instructions;
        }
    }
    Ok(program)
}
fn append_cleanup(
    f: &Function,
    structs: crate::aggregate::Types<'_>,
    state: &[u8],
    scope: usize,
    span: crate::source::Span,
    instructions: &mut Vec<Instruction>,
) {
    let mut order: Vec<_> = (0..f.places.len()).collect();
    order.sort_by_key(|id| std::cmp::Reverse(binding_analysis::cleanup_order(f, *id)));
    for id in order {
        let p = &f.places[id];
        if p.scope == scope
            && p.kind != PlaceKind::Receiver
            && needs_drop(p.ty, structs)
            && state[id] & INITIALIZED != 0
        {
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
}
