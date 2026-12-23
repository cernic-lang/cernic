use super::*;
use crate::enums::{ArmPlan, MatchPlan};
impl Checker<'_> {
    fn prepare_match(&mut self, m: &Match) -> Result<MatchPlan, Diagnostic> {
        if let Some(plan) = self.info.matches.get(&m.span) {
            return Ok(plan.clone());
        }
        let scrutinee = ungroup(&m.scrutinee);
        self.info.inspections.insert(scrutinee.span);
        let ty = self.expression(&m.scrutinee, None)?;
        let Type::Enum(nominal) = ty else {
            return Err(error(m.scrutinee.span, "match requires an enum scrutinee"));
        };
        crate::constant_values::charge(
            self.match_work,
            self.structs[nominal].variants.as_ref().unwrap().len() + m.arms.len(),
            crate::enum_resources::MAX_WORK,
            m.span,
            "match selection metadata",
        )?;
        let materialized = self
            .info
            .materializations
            .iter()
            .any(|(span, _)| *span == scrutinee.span);
        let consuming = materialized
            || !matches!(
                &scrutinee.kind,
                ExprKind::Name(_) | ExprKind::Field { .. } | ExprKind::Deref(_)
            );
        for arm in &m.arms {
            crate::constant_values::charge(
                self.match_work,
                arm.pattern.binding_count(),
                crate::enum_resources::MAX_WORK,
                arm.span,
                "match selection metadata",
            )?;
        }
        let (patterns, cases) = crate::enums::patterns(m, nominal, self.types(), consuming)?;
        let parent = self.scope;
        let mut arms = Vec::new();
        for (a, pattern) in m.arms.iter().zip(patterns) {
            let scope = self.info.scopes.len();
            self.info.scopes.push(Scope {
                parent: Some(parent),
                span: a.span,
            });
            self.scope = scope;
            let mut bindings = Vec::new();
            for (component, name) in pattern.names.into_iter().enumerate() {
                if let Some(name) = name {
                    let ty = self.structs[nominal].variants.as_ref().unwrap()
                        [pattern.variant.unwrap()]
                    .fields[component]
                        .1;
                    if !consuming && !self.capabilities.get(ty).copy {
                        return Err(error(
                            name.span,
                            "read-only matching cannot extract a non-Copy payload",
                        ));
                    }
                    let id = self.info.locals.len();
                    self.declare(&name, ty, false)?;
                    bindings.push(Some(id));
                } else {
                    bindings.push(None);
                }
            }
            arms.push(ArmPlan {
                variant: pattern.variant,
                bindings,
                scope,
            });
        }
        self.scope = parent;
        let plan = MatchPlan {
            nominal,
            consuming,
            cases,
            arms,
        };
        self.info.matches.insert(m.span, plan.clone());
        Ok(plan)
    }
    pub(super) fn established_match(&mut self, m: &Match) -> Result<Option<Type>, Diagnostic> {
        if self.advanced_needed(m) {
            self.advanced_established(m)
        } else {
            self.basic_established(m)
        }
    }
    fn basic_established(&mut self, m: &Match) -> Result<Option<Type>, Diagnostic> {
        let plan = self.prepare_match(m)?;
        let parent = self.scope;
        let mut known = Vec::new();
        for (arm, checked) in m.arms.iter().zip(&plan.arms) {
            self.scope = checked.scope;
            if let MatchBody::Expression(e) = &arm.body
                && let Some(ty) = self.established(e)?
            {
                known.push(ty);
            }
        }
        self.scope = parent;
        let result = known
            .iter()
            .copied()
            .find(|to| known.iter().all(|from| from == to || from.widens_to(*to)));
        if result.is_none() && !known.is_empty() {
            return Err(error(m.span, "incompatible match result types"));
        }
        Ok(result)
    }
    pub(super) fn match_statement(
        &mut self,
        m: &Match,
        result_type: Type,
    ) -> Result<Flow, Diagnostic> {
        if self.advanced_needed(m) {
            self.advanced_statement(m, result_type)
        } else {
            self.basic_statement(m, result_type)
        }
    }
    fn basic_statement(&mut self, m: &Match, result_type: Type) -> Result<Flow, Diagnostic> {
        let plan = self.prepare_match(m)?;
        let parent = self.scope;
        let mut flow = Flow::default();
        for (index, (arm, checked)) in m.arms.iter().zip(&plan.arms).enumerate() {
            self.scope = checked.scope;
            let MatchBody::Block(body) = &arm.body else {
                return Err(error(arm.span, "statement match requires block arms"));
            };
            let branch = self.statements(&body.statements, result_type)?;
            if plan.cases.contains(&index) {
                flow = flow.union(branch);
            }
        }
        self.scope = parent;
        self.info.matches.insert(m.span, plan);
        Ok(flow)
    }
    pub(super) fn match_value(
        &mut self,
        m: &Match,
        context: Option<Type>,
    ) -> Result<Type, Diagnostic> {
        if self.advanced_needed(m) {
            self.advanced_value(m, context)
        } else {
            self.basic_value(m, context)
        }
    }
    fn basic_value(&mut self, m: &Match, context: Option<Type>) -> Result<Type, Diagnostic> {
        let plan = self.prepare_match(m)?;
        let parent = self.scope;
        let mut known = Vec::new();
        for (arm, checked) in m.arms.iter().zip(&plan.arms) {
            self.scope = checked.scope;
            let MatchBody::Expression(e) = &arm.body else {
                return Err(error(arm.span, "match expression requires expression arms"));
            };
            if let Some(t) = self.established(e)? {
                known.push(t);
            }
        }
        let expected = context.or_else(|| {
            known
                .iter()
                .copied()
                .find(|to| known.iter().all(|from| from == to || from.widens_to(*to)))
        });
        if expected.is_none() && !known.is_empty() {
            return Err(error(m.span, "incompatible match result types"));
        }
        let mut result = expected;
        for (arm, checked) in m.arms.iter().zip(&plan.arms) {
            self.scope = checked.scope;
            let MatchBody::Expression(e) = &arm.body else {
                unreachable!()
            };
            let ty = self.expression(e, result)?;
            let wanted = *result.get_or_insert(ty);
            self.adapt(e.span, ty, wanted, "incompatible match arm result")?;
        }
        self.scope = parent;
        let result = result.unwrap_or(Type::Unit);
        if result.referent().is_some() {
            return Err(error(m.span, "reference-valued match results are deferred"));
        }
        self.info.matches.insert(m.span, plan);
        Ok(result)
    }
}
