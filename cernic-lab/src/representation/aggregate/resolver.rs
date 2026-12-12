#[path = "sum.rs"]
mod sum;
use super::*;
use crate::representation::{
    layout::{self, Layout, ValidatedLayout},
    storage::{repeat_layout, RepeatedStorage},
    target::Target,
};
use crate::{inspection::TypeView, CanonicalType, Limits, Type};
use std::rc::Rc;
pub use sum::*;

#[derive(Debug)]
pub struct FieldMetadata {
    name: Option<String>,
    child: usize,
}
impl FieldMetadata {
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}
#[derive(Debug)]
pub enum Representation {
    Pointer {
        kind: crate::PointerKind,
        referent: Rc<CanonicalType>,
        layout: ValidatedLayout,
        target_facts: crate::representation::pointer::PointerTargetConfig,
    },
    SequenceView {
        kind: crate::ViewKind,
        element: Rc<CanonicalType>,
        placement: AggregateLayout,
        target_facts: crate::representation::pointer::PointerTargetConfig,
    },
    Sum(Box<SumRepresentation>),
    Primitive(ValidatedLayout),
    Struct {
        placement: AggregateLayout,
        fields: Vec<FieldMetadata>,
    },
    Tuple {
        placement: AggregateLayout,
        fields: Vec<FieldMetadata>,
    },
    Array {
        storage: RepeatedStorage,
        element: usize,
    },
}
impl Representation {
    pub fn layout(&self) -> ValidatedLayout {
        match self {
            Self::Pointer { layout, .. } => *layout,
            Self::SequenceView { placement, .. } => placement.layout(),
            Self::Sum(s) => s.layout(),
            Self::Primitive(l) => *l,
            Self::Struct { placement, .. } | Self::Tuple { placement, .. } => placement.layout(),
            Self::Array { storage, .. } => ValidatedLayout::try_from(Layout {
                size: storage.extent(),
                alignment: storage.alignment(),
            })
            .expect("established repeated storage"),
        }
    }
}
#[derive(Debug)]
pub struct RepresentationNode {
    identity: Rc<CanonicalType>,
    representation: Representation,
}
impl RepresentationNode {
    pub fn identity(&self) -> &CanonicalType {
        &self.identity
    }
    pub fn representation(&self) -> &Representation {
        &self.representation
    }
    pub fn layout(&self) -> ValidatedLayout {
        self.representation.layout()
    }
}
/// Owned, immutable arena. Child indices are navigable only through this result.
/// No external representation injection; queries cannot mix target/policy contexts.
#[derive(Debug)]
pub struct Analysis {
    pub(super) nodes: Vec<RepresentationNode>,
    pub(super) root: usize,
    pub(super) limits: AnalysisLimits,
    used: Accounting,
    target: Target,
    sum_limits: SumLimits,
}
impl Analysis {
    pub fn root(&self) -> &RepresentationNode {
        &self.nodes[self.root]
    }
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
    pub fn accounting(&self) -> Accounting {
        self.used
    }
}
pub struct Resolver<'a, 's> {
    registry: &'a StructRegistry<'s>,
    target: &'a Target,
    policy: PlacementPolicy,
    limits: AnalysisLimits,
    sum_policy: SumPolicy,
    sum_limits: SumLimits,
}
impl<'a, 's> Resolver<'a, 's> {
    pub fn new(
        registry: &'a StructRegistry<'s>,
        target: &'a Target,
        policy: PlacementPolicy,
        limits: AnalysisLimits,
    ) -> Result<Self> {
        Ok(Self {
            registry,
            target,
            policy,
            limits: limits.validate()?,
            sum_policy: SumPolicy::Explicit,
            sum_limits: SumLimits::default(),
        })
    }
    /// Establishes input identity in the registry's context, never in a foreign
    /// context selected by a caller-provided canonical token.
    pub fn analyze(&self, ty: &Type) -> Result<Analysis> {
        let mut state = State {
            resolver: self,
            budget: Budget::new(self.limits)?,
            active: vec![],
            nodes: vec![],
        };
        let root_type = state.establish(ty)?;
        let root = state.resolve(root_type, 0)?;
        Ok(Analysis {
            nodes: state.nodes,
            root,
            limits: self.limits,
            used: state.budget.used,
            target: self.target.clone(),
            sum_limits: self.sum_limits,
        })
    }
}
struct State<'a, 'b, 's> {
    resolver: &'a Resolver<'b, 's>,
    budget: Budget,
    active: Vec<Rc<CanonicalType>>,
    nodes: Vec<RepresentationNode>,
}
impl State<'_, '_, '_> {
    fn establish(&mut self, t: &Type) -> Result<Rc<CanonicalType>> {
        self.budget.work()?;
        // Canonicalization performs its own bounded traversal before producing
        // the tree. Subsequent structural copies are separately charged.
        let remaining = self.budget.limits.substitution - self.budget.used.constructed_nodes;
        if remaining == 0 {
            return Err(Cause::Substitution(self.budget.limits.substitution).into());
        }
        let canonical = self.resolver.registry.semantic.canonicalize_with_limits(
            t,
            Limits {
                max_depth: 128,
                max_nodes: remaining.min(10_000),
            },
        )?;
        substitution::charge_canonical(canonical.inspect(), &mut self.budget, 0)?;
        Ok(Rc::new(canonical))
    }
    fn resolve(&mut self, ty: Rc<CanonicalType>, depth: usize) -> Result<usize> {
        self.budget.work()?;
        if self.active.iter().any(|a| a == &ty) {
            return Err(Cause::Cycle.into());
        }
        if depth > self.budget.limits.depth {
            return Err(Cause::Depth(self.budget.limits.depth).into());
        }
        // The completed arena doubles as a per-analysis success cache. Active
        // cycles and depth are checked first; failed/in-progress nodes are absent.
        // No tree is cloned when a repeated child reuses an established node.
        for (index, node) in self.nodes.iter().enumerate() {
            self.budget.work()?;
            if node.identity == ty {
                return Ok(index);
            }
        }
        self.active.push(Rc::clone(&ty));
        let outcome = self.build(&ty, depth);
        self.active.pop();
        let representation = outcome?;
        let index = self.nodes.len();
        self.nodes.push(RepresentationNode {
            identity: ty,
            representation,
        });
        Ok(index)
    }
    fn child(&mut self, t: &Type, depth: usize) -> Result<usize> {
        let c = self.establish(t)?;
        self.resolve(c, depth + 1)
    }
    fn build(&mut self, ty: &CanonicalType, depth: usize) -> Result<Representation> {
        let path_limit = self.budget.limits.diagnostic_path;
        match ty.inspect().view() {
            TypeView::Pointer { kind, referent } => {
                let raw = substitution::copy_canonical(referent, &mut self.budget, 0)?;
                let referent = self.establish(&raw)?;
                let layout =
                    crate::representation::pointer::pointer_layout(self.resolver.target, kind)?;
                Ok(Representation::Pointer {
                    kind,
                    referent,
                    layout,
                    target_facts: self.resolver.target.pointer_configuration().clone(),
                })
            }
            TypeView::SequenceView { kind, element } => {
                let raw = substitution::copy_canonical(element, &mut self.budget, 0)?;
                let element = self.establish(&raw)?;
                let pointer_kind = match kind {
                    crate::ViewKind::Read => crate::PointerKind::ReadReference,
                    crate::ViewKind::Mutable => crate::PointerKind::MutableReference,
                };
                let pointer = crate::representation::pointer::pointer_layout(
                    self.resolver.target,
                    pointer_kind,
                )?;
                let count = self.establish(&Type::Primitive(crate::Primitive::Usize))?;
                let count =
                    ValidatedLayout::try_from(layout::layout(&count, self.resolver.target)?)?;
                self.budget.fields(2)?;
                let placement = place_fields(
                    &[
                        ResolvedField {
                            semantic_index: 0,
                            layout: pointer,
                        },
                        ResolvedField {
                            semantic_index: 1,
                            layout: count,
                        },
                    ],
                    PlacementPolicy::DeclarationOrder,
                    self.resolver.target.layout_limits(),
                )?;
                Ok(Representation::SequenceView {
                    kind,
                    element,
                    placement,
                    target_facts: self.resolver.target.pointer_configuration().clone(),
                })
            }
            TypeView::Primitive(_) => {
                let l = ValidatedLayout::try_from(layout::layout(ty, self.resolver.target)?)?;
                l.check_target(self.resolver.target.layout_limits())?;
                Ok(Representation::Primitive(l))
            }
            TypeView::Array(element, count) => {
                let result = (|| {
                    let t = substitution::copy_canonical(element, &mut self.budget, 0)?;
                    self.child(&t, depth)
                })();
                let element = result.map_err(|e| e.at(Dependency::ArrayElement, path_limit))?;
                let storage = repeat_layout(
                    &self.nodes[element].layout(),
                    count,
                    self.resolver.target.layout_limits(),
                )
                .map_err(AggregateError::from)
                .map_err(|e| e.at(Dependency::ArrayElement, path_limit))?;
                Ok(Representation::Array { storage, element })
            }
            TypeView::Tuple(elements) => {
                self.budget.fields(elements.iter().len())?;
                let mut fields = Vec::new();
                for (i, e) in elements.iter().enumerate() {
                    let child = (|| {
                        self.budget.work()?;
                        let t = substitution::copy_canonical(e, &mut self.budget, 0)?;
                        self.child(&t, depth)
                    })()
                    .map_err(|e| e.at(Dependency::Tuple(i), path_limit))?;
                    fields.push(FieldMetadata { name: None, child });
                }
                let placement = self.place(&fields)?;
                Ok(Representation::Tuple { placement, fields })
            }
            TypeView::Nominal(id, args) => {
                let result = (|| {
                    if let Some(definition) = self.resolver.registry.enum_definition(id) {
                        return self
                            .build_sum(definition, args, depth)
                            .map(|s| Representation::Sum(Box::new(s)));
                    }
                    let definition = self.resolver.registry.definition(id).ok_or_else(|| {
                        AggregateError::from(Cause::MissingDefinition(id.clone()))
                    })?;
                    self.budget.fields(definition.fields.len())?;
                    let mut fields = Vec::new();
                    for (i, f) in definition.fields.iter().enumerate() {
                        let child = (|| {
                            self.budget.work()?;
                            let t = substitution::substitute(&f.ty, args, &mut self.budget, 0)?;
                            self.child(&t, depth)
                        })()
                        .map_err(|e| {
                            e.at(
                                Dependency::Field {
                                    index: i,
                                    name: f.name.clone(),
                                },
                                path_limit,
                            )
                        })?;
                        fields.push(FieldMetadata {
                            name: Some(f.name.clone()),
                            child,
                        });
                    }
                    let placement = self.place(&fields)?;
                    Ok(Representation::Struct { placement, fields })
                })();
                result.map_err(|e: AggregateError| {
                    let step = if args.iter().len() == 0 {
                        Dependency::Nominal(id.clone())
                    } else {
                        let arguments = args
                            .iter()
                            .take(8)
                            .map(|arg| match arg {
                                crate::inspection::ArgumentRef::Const(c) => {
                                    format!("{:?}:{}", c.ty, c.value)
                                }
                                crate::inspection::ArgumentRef::Type(t) => match t.view() {
                                    TypeView::Pointer { kind, .. } => format!("pointer {kind:?}"),
                                    TypeView::SequenceView { kind, .. } => format!("view {kind:?}"),
                                    TypeView::Primitive(p) => format!("{p:?}"),
                                    TypeView::Nominal(d, _) => format!(
                                        "nominal {}",
                                        d.0.chars().take(64).collect::<String>()
                                    ),
                                    TypeView::Tuple(e) => format!("tuple({})", e.iter().len()),
                                    TypeView::Array(_, n) => format!("array[{n}]"),
                                },
                            })
                            .collect();
                        Dependency::Instantiation {
                            declaration: id.clone(),
                            arguments,
                            omitted: args.iter().len().saturating_sub(8),
                        }
                    };
                    e.at(step, path_limit)
                })
            }
        }
    }
    fn place(&mut self, fields: &[FieldMetadata]) -> Result<AggregateLayout> {
        let resolved: Vec<_> = fields
            .iter()
            .enumerate()
            .map(|(i, f)| ResolvedField {
                semantic_index: i,
                layout: self.nodes[f.child].layout(),
            })
            .collect();
        place_fields(
            &resolved,
            self.resolver.policy,
            self.resolver.target.layout_limits(),
        )
    }
}

pub(super) fn field_child(f: &FieldMetadata) -> usize {
    f.child
}
