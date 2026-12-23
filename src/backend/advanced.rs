use super::*;
pub(super) fn source(i: &ir::InstructionKind) -> Option<&crate::enums::ObservationSource> {
    match i {
        ir::InstructionKind::EnumSelect { source, .. } => Some(source),
        ir::InstructionKind::MatchCapture(c) => Some(&c.source),
        _ => None,
    }
}
pub(super) fn offset(mut ty: Type, path: ProjectionPath, types: Types<'_>) -> Result<i32, String> {
    let mut total = 0i32;
    for step in path.as_slice() {
        let (next, amount) = match (*step, ty) {
            (
                ProjectionStep::Variant {
                    nominal,
                    variant,
                    component,
                },
                Type::Enum(n),
            ) if usize::from(nominal) == n => {
                let (_, offsets) = crate::native_layout::enum_layout(n, types)?;
                (
                    types.structs[n].variants.as_ref().unwrap()[usize::from(variant)].fields
                        [usize::from(component)]
                    .1,
                    offsets[usize::from(variant)][usize::from(component)],
                )
            }
            (ProjectionStep::Field(field), Type::Struct(n)) => {
                let l = layout(ty, types)?;
                (types.structs[n].fields[field].1, l.field_offsets[field])
            }
            (ProjectionStep::Index(index), Type::Array(n)) => {
                let element = types.arrays[n].element;
                let size = layout(element, types)?.size;
                let amount = u32::try_from(index)
                    .ok()
                    .and_then(|i| size.checked_mul(i))
                    .and_then(|x| i32::try_from(x).ok())
                    .ok_or("pattern array offset overflow")?;
                (element, amount)
            }
            _ => return Err("invalid native pattern projection".into()),
        };
        total = total
            .checked_add(amount)
            .ok_or("native pattern offset overflow")?;
        ty = next;
    }
    Ok(total)
}
pub(super) fn probe(
    b: &mut FunctionBuilder<'_>,
    pattern: &std::sync::Arc<crate::patterns::Node>,
    pointer: cl::Value,
    world: Types<'_>,
) -> Result<cl::Value, String> {
    use crate::patterns::Kind;
    let fail = b.create_block();
    let done = b.create_block();
    let result = b.declare_var(types::I8);
    let mut pending = vec![(pattern.clone(), 0i32)];
    while let Some((p, offset)) = pending.pop() {
        match &p.kind {
            Kind::Any { .. } => {}
            Kind::Interval { lo, hi } => {
                if p.ty == Type::Unit {
                    continue;
                }
                let ty = machine_type(p.ty).ok_or("invalid native literal pattern")?;
                let value = b.ins().load(ty, cl::MemFlagsData::new(), pointer, offset);
                let low = b.ins().iconst(ty, *lo as i64);
                let high = b.ins().iconst(ty, *hi as i64);
                let ge = b.ins().icmp(
                    if p.ty.signed() {
                        IntCC::SignedGreaterThanOrEqual
                    } else {
                        IntCC::UnsignedGreaterThanOrEqual
                    },
                    value,
                    low,
                );
                let le = b.ins().icmp(
                    if p.ty.signed() {
                        IntCC::SignedLessThanOrEqual
                    } else {
                        IntCC::UnsignedLessThanOrEqual
                    },
                    value,
                    high,
                );
                let matched = b.ins().band(ge, le);
                let next = b.create_block();
                b.ins().brif(matched, next, &[], fail, &[]);
                b.switch_to_block(next);
            }
            Kind::Product { variant, fields } => {
                let offsets = if let Some(v) = variant {
                    let Type::Enum(n) = p.ty else {
                        return Err("native variant identity".into());
                    };
                    let tag = b
                        .ins()
                        .load(types::I32, cl::MemFlagsData::new(), pointer, offset);
                    let expected = b.ins().iconst(types::I32, *v as i64);
                    let matched = b.ins().icmp(IntCC::Equal, tag, expected);
                    let next = b.create_block();
                    b.ins().brif(matched, next, &[], fail, &[]);
                    b.switch_to_block(next);
                    crate::native_layout::enum_layout(n, world)?.1[*v].clone()
                } else {
                    match p.ty {
                        Type::Struct(_) => layout(p.ty, world)?.field_offsets,
                        Type::Array(n) => {
                            let stride = layout(world.arrays[n].element, world)?.size;
                            (0..fields.len())
                                .map(|i| {
                                    i32::try_from(i)
                                        .ok()
                                        .and_then(|i| i.checked_mul(stride as i32))
                                        .ok_or("pattern stride overflow".to_owned())
                                })
                                .collect::<Result<Vec<_>, _>>()?
                        }
                        _ => return Err("native product pattern type".into()),
                    }
                };
                for (child, relative) in fields.iter().zip(offsets).rev() {
                    pending.push((
                        child.clone(),
                        offset
                            .checked_add(relative)
                            .ok_or("pattern extent overflow")?,
                    ));
                }
            }
            Kind::Or(_) => return Err("unexpanded native alternative".into()),
        }
    }
    let yes = b.ins().iconst(types::I8, 1);
    b.def_var(result, yes);
    b.ins().jump(done, &[]);
    b.switch_to_block(fail);
    let no = b.ins().iconst(types::I8, 0);
    b.def_var(result, no);
    b.ins().jump(done, &[]);
    b.switch_to_block(done);
    Ok(b.use_var(result))
}
