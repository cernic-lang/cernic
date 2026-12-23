use super::*;
impl Builder<'_> {
    pub(super) fn lower_match(
        &mut self,
        m: &ast::Match,
        result: Option<Type>,
    ) -> Result<Option<Value>, LoweringError> {
        if self.records.advanced_matches.contains_key(&m.span) {
            self.lower_advanced(m, result)
        } else {
            self.lower_basic_match(m, result)
        }
    }
    fn lower_basic_match(
        &mut self,
        m: &ast::Match,
        result: Option<Type>,
    ) -> Result<Option<Value>, LoweringError> {
        let plan = self
            .records
            .matches
            .get(&m.span)
            .ok_or_else(|| bug("match plan"))?
            .clone();
        let parent = self.scope;
        let destination = result.map(|ty| self.internal(ty, m.span));
        let source = if plan.consuming {
            crate::enums::ObservationSource::Value(self.expression(&m.scrutinee)?.id)
        } else {
            self.enum_source(&m.scrutinee)?
        };
        let selection = self.emit(
            InstructionKind::EnumSelect {
                source: Box::new(source),
                consuming: plan.consuming,
            },
            Type::EnumSelection(plan.nominal, plan.consuming),
            m.scrutinee.span,
        )?;
        let blocks: Vec<_> = plan
            .arms
            .iter()
            .enumerate()
            .map(|(i, _)| plan.cases.contains(&i).then(|| self.block()))
            .collect();
        self.terminate(
            TerminatorKind::EnumSwitch {
                selection: selection.id,
                targets: plan.cases.iter().map(|i| blocks[*i].unwrap()).collect(),
            },
            m.span,
        )?;
        let mut continuation = None;
        for ((arm, checked), block) in m.arms.iter().zip(&plan.arms).zip(blocks) {
            let Some(block) = block else { continue };
            self.current = Some(block);
            self.scope = checked.scope;
            self.enter_scope(arm.span)?;
            for local in checked.bindings.iter().flatten() {
                self.effect(InstructionKind::Declare(PlaceId(*local)), arm.span)?;
            }
            self.effect(
                InstructionKind::EnumBind {
                    selection: selection.id,
                    variant: checked.variant,
                    bindings: checked.bindings.iter().map(|p| p.map(PlaceId)).collect(),
                },
                arm.span,
            )?;
            match &arm.body {
                ast::MatchBody::Block(body) => self.statements(&body.statements)?,
                ast::MatchBody::Expression(expr) => {
                    let value = self.expression(expr)?;
                    self.store(
                        destination.ok_or_else(|| bug("match expression destination"))?,
                        value,
                        expr.span,
                    )?;
                }
            }
            if self.current.is_some() {
                self.leave_to(parent, arm.span)?;
                let next = *continuation.get_or_insert_with(|| self.block());
                self.terminate(TerminatorKind::Jump(next), arm.span)?;
            }
        }
        self.scope = parent;
        self.current = continuation;
        destination.map(|p| self.load(p, m.span)).transpose()
    }
}
