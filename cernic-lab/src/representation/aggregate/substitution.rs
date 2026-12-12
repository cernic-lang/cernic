use super::*;
use crate::{
    inspection::{ArgumentRef, Arguments, TypeRef, TypeView},
    Argument, Type,
};

pub(crate) fn charge_canonical(t: TypeRef<'_>, b: &mut Budget, d: usize) -> Result<()> {
    b.node(d)?;
    match t.view() {
        TypeView::Primitive(_) => {}
        TypeView::Pointer { referent, .. } => charge_canonical(referent, b, d + 1)?,
        TypeView::SequenceView { element, .. } => charge_canonical(element, b, d + 1)?,
        TypeView::Tuple(es) => {
            for e in es.iter() {
                charge_canonical(e, b, d + 1)?;
            }
        }
        TypeView::Array(e, _) => charge_canonical(e, b, d + 1)?,
        TypeView::Nominal(_, args) => {
            for a in args.iter() {
                b.node(d + 1)?;
                if let ArgumentRef::Type(t) = a {
                    charge_canonical(t, b, d + 1)?;
                }
            }
        }
    }
    Ok(())
}

/// Every copied canonical subtree node and generic argument is charged before
/// allocation. Expanded arguments cannot masquerade as one construction unit.
pub(crate) fn copy_canonical(t: TypeRef<'_>, b: &mut Budget, d: usize) -> Result<Type> {
    b.node(d)?;
    Ok(match t.view() {
        TypeView::Pointer { kind, referent } => Type::Pointer {
            kind,
            referent: Box::new(copy_canonical(referent, b, d + 1)?),
        },
        TypeView::SequenceView { kind, element } => Type::SequenceView {
            kind,
            element: Box::new(copy_canonical(element, b, d + 1)?),
        },
        TypeView::Primitive(p) => Type::Primitive(p),
        TypeView::Tuple(es) => Type::Tuple(
            es.iter()
                .map(|e| copy_canonical(e, b, d + 1))
                .collect::<Result<_>>()?,
        ),
        TypeView::Array(e, n) => Type::Array(Box::new(copy_canonical(e, b, d + 1)?), n),
        TypeView::Nominal(id, args) => {
            let mut out = Vec::new();
            for a in args.iter() {
                b.node(d + 1)?;
                out.push(match a {
                    ArgumentRef::Type(t) => Argument::Type(copy_canonical(t, b, d + 1)?),
                    ArgumentRef::Const(c) => Argument::Const(c.clone()),
                });
            }
            Type::Nominal(id.clone(), out)
        }
    })
}
fn argument<'a>(args: Arguments<'a>, i: usize) -> Result<ArgumentRef<'a>> {
    args.get(i)
        .ok_or_else(|| Cause::UnresolvedDependency(format!("argument {i}")).into())
}
pub(crate) fn substitute(
    e: &FieldTypeExpr,
    args: Arguments<'_>,
    b: &mut Budget,
    d: usize,
) -> Result<Type> {
    b.work()?; // expression visit, distinct from output node construction
    match e {
        FieldTypeExpr::Pointer { kind, referent } => {
            b.node(d)?;
            Ok(Type::Pointer {
                kind: *kind,
                referent: Box::new(substitute(referent, args, b, d + 1)?),
            })
        }
        FieldTypeExpr::SequenceView { kind, element } => {
            b.node(d)?;
            Ok(Type::SequenceView {
                kind: *kind,
                element: Box::new(substitute(element, args, b, d + 1)?),
            })
        }
        FieldTypeExpr::Concrete(t) => definitions::copy_raw(t, b, d),
        FieldTypeExpr::TypeParameter(i) => match argument(args, *i)? {
            ArgumentRef::Type(t) => copy_canonical(t, b, d),
            _ => Err(Cause::ParameterKind(*i).into()),
        },
        FieldTypeExpr::Tuple(es) => {
            b.node(d)?;
            Ok(Type::Tuple(
                es.iter()
                    .map(|e| substitute(e, args, b, d + 1))
                    .collect::<Result<_>>()?,
            ))
        }
        FieldTypeExpr::Array { element, length } => {
            b.node(d)?;
            let n = match length {
                LengthExpr::Literal(n) => *n,
                LengthExpr::ConstParameter(i) => {
                    b.work()?;
                    match argument(args, *i)? {
                        ArgumentRef::Const(c) => u64::try_from(c.value)
                            .map_err(|_| AggregateError::from(Cause::InvalidLength(c.value)))?,
                        _ => return Err(Cause::ParameterKind(*i).into()),
                    }
                }
            };
            Ok(Type::Array(
                Box::new(substitute(element, args, b, d + 1)?),
                n,
            ))
        }
        FieldTypeExpr::Nominal {
            declaration,
            arguments,
        } => {
            b.node(d)?;
            let mut out = Vec::new();
            for a in arguments {
                b.node(d + 1)?;
                out.push(match a {
                    FieldArgumentExpr::Type(e) => Argument::Type(substitute(e, args, b, d + 1)?),
                    FieldArgumentExpr::Const(c) => Argument::Const(c.clone()),
                    FieldArgumentExpr::ConstParameter(i) => match argument(args, *i)? {
                        ArgumentRef::Const(c) => Argument::Const(c.clone()),
                        _ => return Err(Cause::ParameterKind(*i).into()),
                    },
                });
            }
            Ok(Type::Nominal(declaration.clone(), out))
        }
    }
}
