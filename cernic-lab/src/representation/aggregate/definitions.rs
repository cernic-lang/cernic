use super::*;
use crate::{Argument, Context, DeclId, Declaration, IntegerConstant, Parameter, Type};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug)]
pub enum FieldTypeExpr {
    Pointer {
        kind: crate::PointerKind,
        referent: Box<FieldTypeExpr>,
    },
    SequenceView {
        kind: crate::ViewKind,
        element: Box<FieldTypeExpr>,
    },
    Concrete(Type),
    TypeParameter(usize),
    Nominal {
        declaration: DeclId,
        arguments: Vec<FieldArgumentExpr>,
    },
    Tuple(Vec<FieldTypeExpr>),
    Array {
        element: Box<FieldTypeExpr>,
        length: LengthExpr,
    },
}
#[derive(Clone, Debug)]
pub enum FieldArgumentExpr {
    Type(FieldTypeExpr),
    Const(IntegerConstant),
    ConstParameter(usize),
}
#[derive(Clone, Debug)]
pub enum LengthExpr {
    Literal(u64),
    ConstParameter(usize),
}
#[derive(Clone, Debug)]
pub struct FieldDefinition {
    pub name: String,
    pub ty: FieldTypeExpr,
}
#[derive(Clone, Debug)]
pub struct StructDefinition {
    pub declaration: DeclId,
    pub fields: Vec<FieldDefinition>,
}
/// Borrows the sole semantic declaration authority. Owned definitions cannot be
/// mutated through accessors; Rust borrowing prevents insertion during analysis.
pub struct StructRegistry<'a> {
    pub(crate) semantic: &'a Context,
    definitions: BTreeMap<DeclId, StructDefinition>,
    pub(super) enums: BTreeMap<DeclId, EnumDefinition>,
}
impl<'a> StructRegistry<'a> {
    pub fn new(semantic: &'a Context) -> Self {
        Self {
            semantic,
            definitions: BTreeMap::new(),
            enums: BTreeMap::new(),
        }
    }
    pub fn definition(&self, id: &DeclId) -> Option<&StructDefinition> {
        self.definitions.get(id)
    }
    pub fn insert(&mut self, definition: StructDefinition) -> Result<()> {
        let id = &definition.declaration;
        if self.definitions.contains_key(id) || self.enums.contains_key(id) {
            return Err(Cause::ConflictingDefinition(id.clone()).into());
        }
        let params = parameters(self.semantic, id)?;
        let mut budget = Budget::new(AnalysisLimits::default())?;
        budget.fields(definition.fields.len())?;
        let mut names = BTreeSet::new();
        for (i, field) in definition.fields.iter().enumerate() {
            if !names.insert(&field.name) {
                return Err(
                    Cause::InvalidDeclaration(format!("duplicate field {}", field.name)).into(),
                );
            }
            validate_expr(&field.ty, params, self.semantic, &mut budget, 0).map_err(|e| {
                e.at(
                    Dependency::Field {
                        index: i,
                        name: field.name.clone(),
                    },
                    64,
                )
                .at(Dependency::Nominal(id.clone()), 64)
            })?;
        }
        self.definitions
            .insert(definition.declaration.clone(), definition);
        Ok(())
    }
}
pub(crate) fn parameters<'a>(ctx: &'a Context, id: &DeclId) -> Result<&'a [Parameter]> {
    match ctx.declaration(id) {
        Some(Declaration::Nominal { parameters }) => Ok(parameters),
        _ => Err(Cause::InvalidDeclaration(format!("not an established nominal: {}", id.0)).into()),
    }
}
fn param(params: &[Parameter], i: usize) -> Result<&Parameter> {
    params
        .get(i)
        .ok_or_else(|| Cause::ParameterReference(i).into())
}
pub(super) fn validate_expr(
    e: &FieldTypeExpr,
    params: &[Parameter],
    ctx: &Context,
    b: &mut Budget,
    depth: usize,
) -> Result<()> {
    b.node(depth)?;
    match e {
        FieldTypeExpr::Pointer { referent, .. } => {
            validate_expr(referent, params, ctx, b, depth + 1)?
        }
        FieldTypeExpr::SequenceView { element, .. } => {
            validate_expr(element, params, ctx, b, depth + 1)?
        }
        FieldTypeExpr::Concrete(t) => {
            let remaining = b.limits.substitution - b.used.constructed_nodes;
            if remaining == 0 {
                return Err(Cause::Substitution(b.limits.substitution).into());
            }
            let canonical = ctx.canonicalize_with_limits(
                t,
                crate::Limits {
                    max_depth: 128,
                    max_nodes: remaining.min(10_000),
                },
            )?;
            super::substitution::charge_canonical(canonical.inspect(), b, 0)?;
        }
        FieldTypeExpr::TypeParameter(i) => {
            if param(params, *i)? != &Parameter::Type {
                return Err(Cause::ParameterKind(*i).into());
            }
        }
        FieldTypeExpr::Tuple(es) => {
            b.fields(es.len())?;
            for e in es {
                validate_expr(e, params, ctx, b, depth + 1)?;
            }
        }
        FieldTypeExpr::Array { element, length } => {
            validate_expr(element, params, ctx, b, depth + 1)?;
            if let LengthExpr::ConstParameter(i) = length {
                b.work()?;
                if !matches!(param(params, *i)?, Parameter::Const(_)) {
                    return Err(Cause::ParameterKind(*i).into());
                }
            }
        }
        FieldTypeExpr::Nominal {
            declaration,
            arguments,
        } => {
            let expected = parameters(ctx, declaration)?;
            if expected.len() != arguments.len() {
                return Err(Cause::InvalidDeclaration("generic argument count".into()).into());
            }
            for (i, (a, p)) in arguments.iter().zip(expected).enumerate() {
                b.work()?;
                match (a, p) {
                    (FieldArgumentExpr::Type(t), Parameter::Type) => {
                        validate_expr(t, params, ctx, b, depth + 1)?
                    }
                    (FieldArgumentExpr::Const(c), Parameter::Const(p)) => {
                        crate::validate_constant(c, *p)?
                    }
                    (FieldArgumentExpr::ConstParameter(n), Parameter::Const(p)) => {
                        if param(params, *n)? != &Parameter::Const(*p) {
                            return Err(Cause::ParameterKind(*n).into());
                        }
                    }
                    _ => return Err(Cause::ParameterKind(i).into()),
                }
            }
        }
    }
    Ok(())
}
/// Bounded copy of a concrete input description; no uncharged recursive clone.
pub(crate) fn copy_raw(t: &Type, b: &mut Budget, d: usize) -> Result<Type> {
    b.node(d)?;
    Ok(match t {
        Type::Pointer { kind, referent } => Type::Pointer {
            kind: *kind,
            referent: Box::new(copy_raw(referent, b, d + 1)?),
        },
        Type::SequenceView { kind, element } => Type::SequenceView {
            kind: *kind,
            element: Box::new(copy_raw(element, b, d + 1)?),
        },
        Type::Primitive(p) => Type::Primitive(*p),
        Type::Alias(id) => Type::Alias(id.clone()),
        Type::Tuple(es) => Type::Tuple(
            es.iter()
                .map(|e| copy_raw(e, b, d + 1))
                .collect::<Result<_>>()?,
        ),
        Type::Array(e, n) => Type::Array(Box::new(copy_raw(e, b, d + 1)?), *n),
        Type::Nominal(id, args) => {
            let mut out = Vec::new();
            for a in args {
                b.node(d + 1)?;
                out.push(match a {
                    Argument::Type(t) => Argument::Type(copy_raw(t, b, d + 1)?),
                    Argument::Const(c) => Argument::Const(c.clone()),
                });
            }
            Type::Nominal(id.clone(), out)
        }
    })
}
