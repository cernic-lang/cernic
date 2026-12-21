//! Immutable semantic values. Handles share compiler data, never runtime owners.
use crate::{
    const_eval::ConstValue,
    diagnostics::{Diagnostic, Phase},
    semantic::Type,
    source::Span,
};

pub const MAX_VALUE_UNITS: usize = 262_144;
pub const MAX_MATERIALIZATION_UNITS: usize = 65_536;

#[derive(Debug, Clone, Default)]
pub struct ValueArena {
    nodes: Vec<Node>,
    stored: usize,
    expanded: usize,
}
#[derive(Debug, Clone)]
struct Node {
    children: Vec<ConstValue>,
    expanded: usize,
}
pub(crate) fn charge(
    total: &mut usize,
    amount: usize,
    limit: usize,
    span: Span,
    resource: &str,
) -> Result<(), Diagnostic> {
    *total = total
        .checked_add(amount)
        .filter(|n| *n <= limit)
        .ok_or_else(|| {
            Diagnostic::new(
                Phase::Semantic,
                span,
                format!("{resource} resource limit exceeded ({limit})"),
            )
        })?;
    Ok(())
}
impl ValueArena {
    pub fn children(&self, value: ConstValue) -> &[ConstValue] {
        match value {
            ConstValue::Aggregate { node, .. } | ConstValue::EnumPayload { node, .. } => {
                &self.nodes[node].children
            }
            _ => &[],
        }
    }
    pub fn expanded(&self, value: ConstValue) -> usize {
        match value {
            ConstValue::Aggregate { node, .. } | ConstValue::EnumPayload { node, .. } => {
                self.nodes[node].expanded
            }
            _ => 1,
        }
    }
    pub(crate) fn insert(
        &mut self,
        ty: Type,
        children: Vec<ConstValue>,
        span: Span,
    ) -> Result<ConstValue, Diagnostic> {
        let mut expanded = 1;
        for child in &children {
            charge(
                &mut expanded,
                self.expanded(*child),
                crate::aggregate::MAX_SUBOBJECTS,
                span,
                "aggregate constant subobject",
            )?;
        }
        charge(
            &mut self.stored,
            1 + children.len(),
            MAX_VALUE_UNITS,
            span,
            "stored aggregate constant",
        )?;
        charge(
            &mut self.expanded,
            expanded,
            MAX_VALUE_UNITS,
            span,
            "expanded aggregate constant construction",
        )?;
        let node = self.nodes.len();
        self.nodes.push(Node { children, expanded });
        Ok(ConstValue::Aggregate { ty, node })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_counters_accept_exact_limits_and_reject_overflow() {
        let span = Span::new(3, 5);
        for limit in [MAX_VALUE_UNITS, MAX_MATERIALIZATION_UNITS, 32768] {
            let mut total = limit - 1;
            charge(&mut total, 1, limit, span, "test").unwrap();
            let e = charge(&mut total, 1, limit, span, "test").unwrap_err();
            assert_eq!(e.span, span);
            assert!(e.message.contains("resource limit"));
        }
        let mut total = usize::MAX;
        assert!(charge(&mut total, 1, usize::MAX, span, "test").is_err());
    }
}
