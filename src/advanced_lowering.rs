use super::*;
use crate::{
    advanced_ir::{Binding, Candidate, Capture},
    patterns::{Access, Mode, RuntimeArm, RuntimeCase},
};
impl Records {
    fn charge_clone(
        &self,
        budget: &mut InstructionBudget,
        span: Span,
    ) -> Result<(), LoweringError> {
        let mut charge = |n| {
            crate::constant_values::charge(
                &mut budget.pattern_work,
                n,
                crate::patterns::MAX_WORK,
                span,
                "runtime pattern lowering",
            )
            .map_err(LoweringError::Resource)
        };
        for n in [
            self.advanced_matches.len(),
            self.matches.len(),
            self.variants.len(),
            self.indexed.len(),
            self.constructions.len(),
            self.materializations.len(),
            self.repetitions.len(),
            self.types.len(),
            self.uses.len(),
            self.widenings.len(),
            self.declarations.len(),
            self.scopes.len(),
        ] {
            charge(n)?;
        }
        for p in self.advanced_matches.values() {
            charge(p.arms.len())?;
            for a in &p.arms {
                charge(a.locals.len())?;
                charge(a.guard_locals.len())?;
            }
        }
        for p in self.matches.values() {
            charge(p.cases.len())?;
            charge(p.arms.len())?;
            for a in &p.arms {
                charge(a.bindings.len())?;
            }
        }
        for (_, fields) in self.variants.values() {
            charge(fields.len())?;
        }
        for p in self.indexed.values() {
            charge(p.path.len())?;
        }
        for p in self.constructions.values() {
            charge(p.fields.len())?;
        }
        Ok(())
    }
    fn remap(&mut self, places: &HashMap<usize, usize>, scopes: &HashMap<usize, usize>) {
        let p = |id: &mut usize| {
            if let Some(new) = places.get(id) {
                *id = *new;
            }
        };
        let s = |id: &mut usize| {
            if let Some(new) = scopes.get(id) {
                *id = *new;
            }
        };
        for r in self.uses.values_mut() {
            match r {
                Resolution::Local(id) | Resolution::Field(id, _) | Resolution::Length(id) => p(id),
                _ => {}
            }
        }
        for id in self.declarations.values_mut() {
            p(&mut id.0);
        }
        for id in self.scopes.values_mut() {
            s(id);
        }
        for plan in self.indexed.values_mut() {
            p(&mut plan.root.0);
        }
        for plan in self.matches.values_mut() {
            for a in &mut plan.arms {
                s(&mut a.scope);
                for id in a.bindings.iter_mut().flatten() {
                    p(id);
                }
            }
        }
        for plan in self.advanced_matches.values_mut() {
            for a in &mut plan.arms {
                s(&mut a.scope);
                s(&mut a.guard_scope);
                for id in &mut a.locals {
                    p(id);
                }
                for id in a.guard_locals.iter_mut().flatten() {
                    p(id);
                }
            }
        }
    }
}
impl Builder<'_> {
    fn pattern_charge(&mut self, n: usize, span: Span) -> Result<(), LoweringError> {
        crate::constant_values::charge(
            &mut self.emitted.pattern_work,
            n,
            crate::patterns::MAX_WORK,
            span,
            "runtime pattern lowering",
        )
        .map_err(LoweringError::Resource)
    }
    fn case_scopes(
        &mut self,
        case: &RuntimeCase,
        arm: &RuntimeArm,
        canonical: &RuntimeCase,
        span: Span,
    ) -> Result<(usize, usize, Vec<Binding>, Vec<Binding>), LoweringError> {
        self.pattern_charge(
            self.function.scopes.len() + self.function.places.len() + case.outputs.len(),
            span,
        )?;
        let mut scopes = HashMap::new();
        let scope_count = self.function.scopes.len();
        for id in 0..scope_count {
            let parent = self.function.scopes[id].parent;
            if id == arm.scope
                || id == arm.guard_scope
                || parent.is_some_and(|s| scopes.contains_key(&s))
            {
                let mut scope = self.function.scopes[id].clone();
                scope.parent = parent.map(|p| scopes.get(&p).copied().unwrap_or(p));
                scopes.insert(id, self.function.scopes.len());
                self.function.scopes.push(scope);
            }
        }
        let body = scopes[&arm.scope];
        let guard = scopes[&arm.guard_scope];
        let mut places = HashMap::new();
        let mut outputs = Vec::new();
        let mut tentative = Vec::new();
        let original_count = self.function.places.len();
        for output in case.outputs.iter() {
            let ty = if output.access == Access::Value {
                output.ty
            } else {
                output
                    .ty
                    .reference(output.access == Access::Exclusive)
                    .ok_or_else(|| bug("payload referent"))?
            };
            let place = PlaceId(self.function.places.len());
            self.function.places.push(Place {
                name: output.name.as_ref().map(|n| n.text.clone()),
                ty,
                mutable: false,
                kind: PlaceKind::Local,
                scope: body,
                span,
            });
            outputs.push(Binding {
                place,
                path: output.path,
                access: output.access,
            });
            if let Some(name) = &output.name {
                let position = canonical
                    .outputs
                    .iter()
                    .position(|o| o.name.as_ref().is_some_and(|n| n.text == name.text))
                    .ok_or_else(|| bug("alternative binding identity"))?;
                places.insert(arm.locals[position], place.0);
                if output.access == Access::Shared
                    || output.access == Access::Value && self.capabilities.get(output.ty).copy
                {
                    let local = PlaceId(self.function.places.len());
                    let mut p = self.function.places[place.0].clone();
                    p.scope = guard;
                    self.function.places.push(p);
                    tentative.push(Binding {
                        place: local,
                        path: output.path,
                        access: output.access,
                    });
                    if let Some(old) = arm.guard_locals[position] {
                        places.insert(old, local.0);
                    }
                }
            }
        }
        for id in 0..original_count {
            let original = &self.function.places[id];
            if let Some(scope) = scopes.get(&original.scope)
                && !places.contains_key(&id)
            {
                let mut p = original.clone();
                p.scope = *scope;
                places.insert(id, self.function.places.len());
                self.function.places.push(p);
            }
        }
        self.records.remap(&places, &scopes);
        Ok((body, guard, outputs, tentative))
    }
    fn canonical_bindings(
        &self,
        case: &RuntimeCase,
        arm: &RuntimeArm,
    ) -> (usize, usize, Vec<Binding>, Vec<Binding>) {
        let outputs = case
            .outputs
            .iter()
            .zip(&arm.locals)
            .map(|(o, p)| Binding {
                place: PlaceId(*p),
                path: o.path,
                access: o.access,
            })
            .collect();
        let tentative = case
            .outputs
            .iter()
            .zip(&arm.guard_locals)
            .filter_map(|(o, p)| {
                if o.access == Access::Shared
                    || o.access == Access::Value && self.capabilities.get(o.ty).copy
                {
                    p.map(|p| Binding {
                        place: PlaceId(p),
                        path: o.path,
                        access: o.access,
                    })
                } else {
                    None
                }
            })
            .collect();
        (arm.scope, arm.guard_scope, outputs, tentative)
    }
    fn capture_advanced(
        &mut self,
        m: &ast::Match,
        plan: &crate::patterns::RuntimePlan,
    ) -> Result<(BlockId, Vec<BlockId>, BlockId), LoweringError> {
        let source = if plan.mode == Mode::Consume {
            crate::enums::ObservationSource::Value(self.expression(&m.scrutinee)?.id)
        } else {
            self.enum_source(&m.scrutinee)?
        };
        let capture = self
            .current
            .ok_or_else(|| bug("match capture continuation"))?;
        self.pattern_charge(plan.cases.len(), m.span)?;
        let tests: Vec<_> = plan.cases.iter().map(|_| self.block()).collect();
        let failure = self.block();
        let candidates = plan
            .cases
            .iter()
            .zip(&tests)
            .map(|(c, test)| Candidate {
                pattern: c.pattern.clone(),
                arm: c.arm,
                test: *test,
                guard: m.arms[c.arm].guard.is_some(),
            })
            .collect();
        self.effect(
            InstructionKind::MatchCapture(Box::new(Capture {
                source,
                ty: plan.ty,
                mode: plan.mode,
                candidates,
                failure,
            })),
            m.span,
        )?;
        self.terminate(
            TerminatorKind::Jump(*tests.first().ok_or_else(|| bug("empty match"))?),
            m.span,
        )?;
        Ok((capture, tests, failure))
    }
    fn probe_advanced(
        &mut self,
        capture: BlockId,
        index: usize,
        next: BlockId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let check = self.emit(
            InstructionKind::MatchProbe {
                capture,
                candidate: index,
            },
            Type::Bool,
            span,
        )?;
        let selected = self.block();
        self.terminate(
            TerminatorKind::Branch {
                condition: check.id,
                then_block: selected,
                else_block: next,
            },
            span,
        )?;
        self.current = Some(selected);
        Ok(())
    }
    fn bind_advanced(
        &mut self,
        capture: BlockId,
        index: usize,
        scope: usize,
        bindings: Vec<Binding>,
        tentative: bool,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.scope = scope;
        self.enter_scope(span)?;
        for b in &bindings {
            self.effect(InstructionKind::Declare(b.place), span)?;
        }
        self.effect(
            InstructionKind::MatchBind {
                capture,
                candidate: index,
                tentative,
                bindings,
            },
            span,
        )
    }
    fn guard_advanced(
        &mut self,
        capture: BlockId,
        index: usize,
        condition: Value,
        failed: BlockId,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.effect(
            InstructionKind::MatchGuard {
                capture,
                candidate: index,
                condition: condition.id,
            },
            span,
        )?;
        let committed = self.block();
        self.terminate(
            TerminatorKind::Branch {
                condition: condition.id,
                then_block: committed,
                else_block: failed,
            },
            span,
        )?;
        self.current = Some(committed);
        Ok(())
    }
    fn fail_advanced(
        &mut self,
        capture: BlockId,
        failure: BlockId,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.current = Some(failure);
        self.effect(InstructionKind::MatchFail(capture), span)?;
        self.terminate(TerminatorKind::Jump(failure), span)
    }
    // Recursive dispatch retains small plans and handles only. Large instruction
    // and projection temporaries live in nonrecursive emission helpers above.
    pub(super) fn lower_advanced(
        &mut self,
        m: &ast::Match,
        result: Option<Type>,
    ) -> Result<Option<Value>, LoweringError> {
        let original = &self.records.advanced_matches[&m.span];
        let mut work = crate::patterns::Budget {
            used: self.emitted.pattern_work,
        };
        work.charge(original.arms.len(), m.span)
            .map_err(LoweringError::Resource)?;
        for a in &original.arms {
            work.charge(a.locals.len(), m.span)
                .map_err(LoweringError::Resource)?;
            work.charge(a.guard_locals.len(), m.span)
                .map_err(LoweringError::Resource)?;
        }
        self.emitted.pattern_work = work.used;
        let plan = original.clone();
        let parent = self.scope;
        let destination = result.map(|t| self.internal(t, m.span));
        let (capture, tests, failure) = self.capture_advanced(m, &plan)?;
        // Only alternatives duplicate arm bodies and require identity remapping.
        // Ordinary nested matches retain the same records without copying them.
        let saved = if plan.cases.windows(2).any(|p| p[0].arm == p[1].arm) {
            self.records.charge_clone(self.emitted, m.span)?;
            Some(self.records.clone())
        } else {
            None
        };
        let mut continuation = None;
        for (index, case) in plan.cases.iter().enumerate() {
            if let Some(saved) = &saved {
                saved.charge_clone(self.emitted, m.span)?;
                self.records = saved.clone();
            }
            self.pattern_charge(plan.cases.len(), m.span)?;
            let arm = &m.arms[case.arm];
            let canonical = plan.cases.iter().find(|c| c.arm == case.arm).unwrap();
            let (body_scope, guard_scope, outputs, tentative) =
                if plan.cases[..index].iter().any(|c| c.arm == case.arm) {
                    self.case_scopes(case, &plan.arms[case.arm], canonical, arm.span)?
                } else {
                    self.canonical_bindings(case, &plan.arms[case.arm])
                };
            self.current = Some(tests[index]);
            self.scope = parent;
            self.probe_advanced(
                capture,
                index,
                tests.get(index + 1).copied().unwrap_or(failure),
                arm.span,
            )?;
            if let Some(guard) = &arm.guard {
                self.bind_advanced(capture, index, guard_scope, tentative, true, guard.span)?;
                let condition = self.expression(guard)?;
                self.leave_to(parent, guard.span)?;
                self.scope = parent;
                let failed = plan
                    .cases
                    .iter()
                    .enumerate()
                    .skip(index + 1)
                    .find(|(_, c)| c.arm != case.arm)
                    .map(|(i, _)| tests[i])
                    .unwrap_or(failure);
                self.guard_advanced(capture, index, condition, failed, guard.span)?;
            }
            self.bind_advanced(capture, index, body_scope, outputs, false, arm.span)?;
            match &arm.body {
                ast::MatchBody::Block(b) => self.statements(&b.statements)?,
                ast::MatchBody::Expression(e) => {
                    let value = self.expression(e)?;
                    self.store(
                        destination.ok_or_else(|| bug("match result"))?,
                        value,
                        e.span,
                    )?;
                }
            }
            if self.current.is_some() {
                self.leave_to(parent, arm.span)?;
                let next = *continuation.get_or_insert_with(|| self.block());
                self.terminate(TerminatorKind::Jump(next), arm.span)?;
            }
        }
        if let Some(saved) = saved {
            self.records = saved;
        }
        self.scope = parent;
        self.fail_advanced(capture, failure, m.span)?;
        self.current = continuation;
        destination.map(|p| self.load(p, m.span)).transpose()
    }
}
