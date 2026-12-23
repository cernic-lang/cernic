use super::*;
use crate::patterns::{self, Access, Mode, RuntimeArm, RuntimeCase, RuntimePlan};
impl Checker<'_> {
    pub(super) fn advanced_needed(&self, m: &Match) -> bool {
        let source = ungroup(&m.scrutinee);
        let fresh = !matches!(
            source.kind,
            ExprKind::Name(_) | ExprKind::Field { .. } | ExprKind::Deref(_)
        ) || self.constant_value(source).ok().flatten().is_some();
        patterns::advanced(m)
            || self
                .established_leaf(source)
                .ok()
                .flatten()
                .is_some_and(|ty| !matches!(ty, Type::Enum(_)))
            || fresh
                && m.arms.iter().any(|a| {
                    matches!(a.pattern, Pattern::Wildcard(_))
                        || a.pattern.names().iter().any(|n| n.text == "_")
                })
    }
    fn prepare_advanced(&mut self, m: &Match) -> Result<RuntimePlan, Diagnostic> {
        if let Some(p) = self.info.advanced_matches.get(&m.span) {
            return Ok(p.clone());
        }
        let source = ungroup(&m.scrutinee);
        self.info.inspections.insert(source.span);
        let ty = self.expression(&m.scrutinee, None)?;
        if ty.referent().is_some() {
            return Err(error(
                source.span,
                "match requires a value or explicit dereference",
            ));
        }
        let fresh = self
            .info
            .materializations
            .iter()
            .any(|(s, _)| *s == source.span)
            || !matches!(
                source.kind,
                ExprKind::Name(_) | ExprKind::Field { .. } | ExprKind::Deref(_)
            );
        if m.mutable && fresh {
            return Err(error(
                m.span,
                "mutable matching requires an existing authorized place",
            ));
        }
        let mode = if m.mutable {
            Mode::Mutable
        } else if fresh {
            Mode::Consume
        } else {
            Mode::Read
        };
        let mut work = patterns::Budget {
            used: *self.match_work,
        };
        let mut rows = Vec::new();
        for arm in &m.arms {
            rows.push((
                patterns::check(&patterns::syntax(&arm.pattern), ty, self.types(), &mut work)?,
                arm.guard.is_some(),
            ));
        }
        patterns::coverage(&rows, ty, self.types(), &mut work, m.span)?;
        let mut cases = Vec::new();
        let mut arms = Vec::new();
        let parent = self.scope;
        for (index, (arm, (pattern, _))) in m.arms.iter().zip(&rows).enumerate() {
            let first = cases.len();
            for pattern in patterns::expand(pattern, &mut work)? {
                let outputs = patterns::extractions(
                    &pattern,
                    mode,
                    self.types(),
                    self.capabilities,
                    &mut work,
                )?;
                if outputs.iter().any(|e| e.access != Access::Value)
                    && self.info.indexed.contains_key(&source.span)
                {
                    return Err(error(
                        arm.span,
                        "persistent runtime-indexed payload loans are deferred",
                    ));
                }
                cases.push(RuntimeCase {
                    pattern,
                    arm: index,
                    outputs: std::sync::Arc::new(outputs),
                });
            }
            let guard_scope = self.info.scopes.len();
            self.info.scopes.push(Scope {
                parent: Some(parent),
                span: arm.span,
            });
            self.scope = guard_scope;
            let canonical = arm.pattern.names();
            let mut guard_locals = Vec::new();
            for output in cases[first].outputs.iter() {
                if let Some(name) = &output.name {
                    let name = canonical
                        .iter()
                        .find(|n| n.text == name.text)
                        .copied()
                        .unwrap();
                    let ty = if output.access == Access::Value {
                        output.ty
                    } else {
                        output
                            .ty
                            .reference(output.access == Access::Exclusive)
                            .unwrap()
                    };
                    let id = self.info.locals.len();
                    self.declare(name, ty, false)?;
                    guard_locals.push(Some(id));
                } else {
                    guard_locals.push(None);
                }
            }
            let scope = self.info.scopes.len();
            self.info.scopes.push(Scope {
                parent: Some(parent),
                span: arm.span,
            });
            self.scope = scope;
            let mut locals = Vec::new();
            for output in cases[first].outputs.iter() {
                let hidden = Name {
                    text: format!("$ignored{}", self.info.locals.len()),
                    span: arm.span,
                };
                let name = output
                    .name
                    .as_ref()
                    .and_then(|name| canonical.iter().find(|n| n.text == name.text).copied())
                    .unwrap_or(&hidden);
                let ty = if output.access == Access::Value {
                    output.ty
                } else {
                    output
                        .ty
                        .reference(output.access == Access::Exclusive)
                        .unwrap()
                };
                locals.push(self.info.locals.len());
                self.declare(name, ty, false)?;
            }
            arms.push(RuntimeArm {
                scope,
                guard_scope,
                locals,
                guard_locals,
            });
        }
        self.scope = parent;
        *self.match_work = work.used;
        let plan = RuntimePlan {
            ty,
            mode,
            cases: std::sync::Arc::new(cases),
            arms,
        };
        self.info.advanced_matches.insert(m.span, plan.clone());
        Ok(plan)
    }
    fn advanced_guards(&mut self, m: &Match, plan: &RuntimePlan) -> Result<(), Diagnostic> {
        for (index, arm) in m.arms.iter().enumerate() {
            if let Some(guard) = &arm.guard {
                self.scope = plan.arms[index].guard_scope;
                let case = plan.cases.iter().find(|c| c.arm == index).unwrap();
                let mut added = Vec::new();
                for (output, place) in case.outputs.iter().zip(&plan.arms[index].guard_locals) {
                    crate::constant_values::charge(
                        self.match_work,
                        1,
                        patterns::MAX_WORK,
                        guard.span,
                        "pattern guard availability",
                    )?;
                    if (output.access == Access::Exclusive
                        || output.access == Access::Value && !self.capabilities.get(output.ty).copy)
                        && let Some(p) = place
                        && self.unavailable_guard_bindings.insert(*p)
                    {
                        added.push(*p);
                    }
                }
                let checked = self.expected(guard, Type::Bool, "match guard requires bool");
                for p in added {
                    self.unavailable_guard_bindings.remove(&p);
                }
                checked?;
            }
        }
        Ok(())
    }
    pub(super) fn advanced_established(&mut self, m: &Match) -> Result<Option<Type>, Diagnostic> {
        let plan = self.prepare_advanced(m)?;
        let parent = self.scope;
        let mut known = Vec::new();
        for (arm, p) in m.arms.iter().zip(&plan.arms) {
            self.scope = p.scope;
            if let MatchBody::Expression(e) = &arm.body
                && let Some(t) = self.established(e)?
            {
                known.push(t);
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
    pub(super) fn advanced_value(
        &mut self,
        m: &Match,
        context: Option<Type>,
    ) -> Result<Type, Diagnostic> {
        let plan = self.prepare_advanced(m)?;
        let parent = self.scope;
        let mut result = context.or(self.advanced_established(m)?);
        self.advanced_guards(m, &plan)?;
        for (arm, p) in m.arms.iter().zip(&plan.arms) {
            self.scope = p.scope;
            let MatchBody::Expression(e) = &arm.body else {
                return Err(error(arm.span, "match expression requires expression arms"));
            };
            let t = self.expression(e, result)?;
            self.adapt(
                e.span,
                t,
                *result.get_or_insert(t),
                "incompatible match arm result",
            )?;
        }
        self.scope = parent;
        let result = result.unwrap_or(Type::Unit);
        if result.referent().is_some() {
            return Err(error(m.span, "reference-valued match results are deferred"));
        }
        Ok(result)
    }
    pub(super) fn advanced_statement(
        &mut self,
        m: &Match,
        result: Type,
    ) -> Result<Flow, Diagnostic> {
        let plan = self.prepare_advanced(m)?;
        let parent = self.scope;
        self.advanced_guards(m, &plan)?;
        let mut flow = Flow::default();
        for (arm, p) in m.arms.iter().zip(&plan.arms) {
            self.scope = p.scope;
            let MatchBody::Block(body) = &arm.body else {
                return Err(error(arm.span, "statement match requires block arms"));
            };
            flow = flow.union(self.statements(&body.statements, result)?);
        }
        self.scope = parent;
        Ok(flow)
    }
}
