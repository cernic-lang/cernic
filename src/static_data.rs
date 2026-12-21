//! Persistent declaration identities and independently checked, flat typed data.
//! Preorder nodes have no evaluator handles or graph edges. Child counts come
//! from exact semantic types; cycles and shared executable backing are unrepresentable.
use crate::{
    aggregate::{Capabilities, Types},
    const_eval::ConstValue,
    constant_values::ValueArena,
    ir::Constant,
    semantic::Type,
    source::Span,
};

pub const MAX_STATICS: usize = 4096;
/// Physical object extents, including padding and minimum addressable backing.
pub const MAX_STATIC_BYTES: usize = 1_048_576;
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StaticId(pub usize);
#[derive(Debug, Clone)]
pub struct StaticValue {
    pub ty: Type,
    /// None denotes an aggregate node, followed by its children in preorder.
    pub primitive: Option<Constant>,
}
#[derive(Debug, Clone)]
pub struct StaticData {
    pub id: StaticId,
    pub name: String,
    pub ty: Type,
    pub initializer: Vec<StaticValue>,
    pub span: Span,
}
pub(crate) fn materialize(
    id: usize,
    s: &crate::named_constants::EvaluatedStatic,
    arena: &ValueArena,
) -> StaticData {
    let mut initializer = Vec::with_capacity(arena.expanded(s.value));
    let mut pending = vec![s.value];
    while let Some(value) = pending.pop() {
        initializer.push(StaticValue {
            ty: value.ty(),
            primitive: match value {
                ConstValue::Aggregate { .. } => None,
                _ => Some(value.ir_constant()),
            },
        });
        pending.extend(arena.children(value).iter().rev().copied());
    }
    StaticData {
        id: StaticId(id),
        name: s.name.clone(),
        ty: s.ty,
        initializer,
        span: s.declaration,
    }
}
pub(crate) fn charge_bytes(total: &mut usize, size: usize) -> Result<(), String> {
    *total = total
        .checked_add(size)
        .filter(|n| *n <= MAX_STATIC_BYTES)
        .ok_or("cumulative static data resource limit exceeded (1048576 bytes)")?;
    Ok(())
}
pub(crate) fn validate(
    statics: &[StaticData],
    types: Types<'_>,
    caps: &Capabilities,
) -> Result<(), String> {
    if statics.len() > MAX_STATICS {
        return Err("static declaration resource limit exceeded (4096)".into());
    }
    let mut names = std::collections::HashSet::new();
    let mut total_nodes = 0usize;
    let mut total_bytes = 0;
    for (id, s) in statics.iter().enumerate() {
        if s.id != StaticId(id) {
            return Err("invalid static declaration identity".into());
        }
        if !names.insert(&s.name) {
            return Err("duplicate static declaration".into());
        }
        if !types.valid(s.ty) {
            return Err("invalid static declared type".into());
        }
        if let Some(reason) = caps.materialization_error(s.ty, types) {
            return Err(format!("ineligible static type: {reason}"));
        }
        total_nodes = total_nodes
            .checked_add(s.initializer.len())
            .filter(|n| *n <= crate::constant_values::MAX_VALUE_UNITS)
            .ok_or("static initializer subobject resource limit exceeded (262144)")?;
        if s.initializer.len() > crate::aggregate::MAX_SUBOBJECTS {
            return Err("static initializer subobject resource limit exceeded (4096)".into());
        }
        let mut pending = vec![(s.ty, 0usize)];
        let mut cursor = 0;
        while let Some((expected, depth)) = pending.pop() {
            if depth > crate::aggregate::MAX_DEPTH {
                return Err("static initializer depth resource limit exceeded (64)".into());
            }
            let value = s
                .initializer
                .get(cursor)
                .ok_or("incomplete static initializer")?;
            cursor += 1;
            if value.ty != expected {
                return Err("static initializer type or nominal identity mismatch".into());
            }
            if let Type::Enum(n) = expected {
                let Some(Constant::Enum(v)) = value.primitive else {
                    return Err("invalid static enum initializer".into());
                };
                let declaration = v
                    .declaration(types)
                    .filter(|_| v.nominal == n)
                    .ok_or("invalid static enum variant")?;
                pending.extend(
                    declaration
                        .fields
                        .iter()
                        .rev()
                        .map(|(_, ty)| (*ty, depth + 1)),
                );
            } else if expected.is_aggregate() {
                if value.primitive.is_some() {
                    return Err("aggregate static initializer requires children".into());
                }
                pending.extend(
                    types
                        .children(expected)
                        .into_iter()
                        .rev()
                        .map(|ty| (ty, depth + 1)),
                );
            } else {
                let valid = match (value.primitive, expected) {
                    (Some(Constant::Enum(v)), Type::Enum(n)) => v.nominal == n && v.valid(types),
                    (Some(Constant::Integer(n)), ty) => ty.integer().is_some_and(|i| i.contains(n)),
                    (Some(Constant::Boolean(_)), Type::Bool)
                    | (Some(Constant::Unit), Type::Unit) => true,
                    _ => false,
                };
                if !valid {
                    return Err("invalid static primitive value or encoding".into());
                }
            }
        }
        if cursor != s.initializer.len() {
            return Err("excess static initializer children".into());
        }
        let layout = crate::native_layout::layout(s.ty, types)?;
        charge_bytes(&mut total_bytes, layout.size.max(1) as usize)?;
    }
    Ok(())
}

/// Called only for independently validated data; charge before allocating bytes.
pub(crate) fn encode(
    s: &StaticData,
    types: Types<'_>,
    total: &mut usize,
    little_endian: bool,
) -> Result<(Vec<u8>, u64), String> {
    let layout = crate::native_layout::layout(s.ty, types)?;
    let size = layout.size.max(1) as usize;
    charge_bytes(total, size)?;
    let mut bytes = vec![0; size];
    let mut pending = vec![(s.ty, 0usize)];
    for value in &s.initializer {
        let (ty, offset) = pending.pop().ok_or("excess static nodes")?;
        if ty != value.ty {
            return Err("static type mismatch during encoding".into());
        }
        if let Type::Enum(n) = ty {
            let Some(Constant::Enum(v)) = value.primitive else {
                return Err("invalid static enum tag".into());
            };
            let (_, fields) = crate::native_layout::enum_layout(n, types)?;
            let declaration = v.declaration(types).ok_or("invalid static enum variant")?;
            for ((_, child), relative) in declaration.fields.iter().zip(&fields[v.index]).rev() {
                pending.push((
                    *child,
                    offset
                        .checked_add(*relative as usize)
                        .ok_or("static enum offset overflow")?,
                ));
            }
        } else if ty.is_aggregate() {
            let child_layout = crate::native_layout::layout(ty, types)?;
            let children = types.children(ty);
            let stride = if let Type::Array(a) = ty {
                crate::native_layout::layout(types.arrays[a].element, types)?.size as usize
            } else {
                0
            };
            for (i, child) in children.into_iter().enumerate().rev() {
                let relative = if matches!(ty, Type::Array(_)) {
                    i.checked_mul(stride)
                        .ok_or("static array offset overflow")?
                } else {
                    child_layout.field_offsets[i] as usize
                };
                pending.push((
                    child,
                    offset
                        .checked_add(relative)
                        .ok_or("static offset overflow")?,
                ));
            }
            continue;
        }
        let mut encoded: Vec<u8> = match (value.primitive, value.ty) {
            (Some(Constant::Integer(n)), ty) if ty.is_integer() => (n as u64).to_le_bytes()
                [..(ty.integer().expect("integer").bits() / 8) as usize]
                .to_vec(),
            (Some(Constant::Enum(v)), Type::Enum(_)) => (v.index as u32).to_le_bytes().to_vec(),
            (Some(Constant::Boolean(b)), Type::Bool) => vec![u8::from(b)],
            (Some(Constant::Unit), Type::Unit) => vec![],
            _ => return Err("invalid static data encoding".into()),
        };
        if !little_endian {
            encoded.reverse();
        }
        let start = offset;
        let end = start
            .checked_add(encoded.len())
            .ok_or("static extent overflow")?;
        bytes
            .get_mut(start..end)
            .ok_or("static data extent outside object")?
            .copy_from_slice(&encoded);
    }
    if !pending.is_empty() {
        return Err("incomplete static nodes".into());
    }
    Ok((bytes, 1u64 << layout.align_shift))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enum_tags_use_target_byte_order_and_single_variants_still_have_four_bytes() {
        let source = crate::source::Source::new(
            "enum encoding",
            "enum E{A,B,C}enum One{Only}static E:E=E::C;static O:One=One::Only;",
        );
        let p = crate::lowering::lower(&crate::check(&source).unwrap()).unwrap();
        let p = p.program();
        let mut total = 0;
        assert_eq!(
            encode(&p.statics[0], p.types(), &mut total, true).unwrap(),
            (vec![2, 0, 0, 0], 4)
        );
        assert_eq!(
            encode(&p.statics[0], p.types(), &mut total, false).unwrap(),
            (vec![0, 0, 0, 2], 4)
        );
        assert_eq!(
            encode(&p.statics[1], p.types(), &mut total, true).unwrap(),
            (vec![0; 4], 4)
        );
        assert_eq!(total, 12);
    }
    #[test]
    fn static_byte_counter_is_checked_and_has_no_partial_charge() {
        let mut total = MAX_STATIC_BYTES - 1;
        charge_bytes(&mut total, 1).unwrap();
        assert!(charge_bytes(&mut total, 1).is_err());
        assert_eq!(total, MAX_STATIC_BYTES);
        let mut total = usize::MAX;
        assert!(charge_bytes(&mut total, 1).is_err());
        assert_eq!(total, usize::MAX);
    }
    #[test]
    fn static_encoding_charges_padding_zero_backing_and_target_byte_order() {
        let types = Types {
            structs: &[],
            arrays: &[],
        };
        let mut s = StaticData {
            id: StaticId(0),
            name: "S".into(),
            ty: Type::U32,
            span: Span::new(0, 0),
            initializer: vec![StaticValue {
                ty: Type::U32,
                primitive: Some(Constant::Integer(0x01020304)),
            }],
        };
        let mut total = 0;
        assert_eq!(
            encode(&s, types, &mut total, true).unwrap(),
            (vec![4, 3, 2, 1], 4)
        );
        assert_eq!(
            encode(&s, types, &mut total, false).unwrap(),
            (vec![1, 2, 3, 4], 4)
        );
        assert_eq!(total, 8);
        s.ty = Type::Unit;
        s.initializer = vec![StaticValue {
            ty: Type::Unit,
            primitive: Some(Constant::Unit),
        }];
        assert_eq!(encode(&s, types, &mut total, true).unwrap(), (vec![0], 1));
        assert_eq!(total, 9);
        let mut exhausted = MAX_STATIC_BYTES;
        assert!(encode(&s, types, &mut exhausted, true).is_err());
        assert_eq!(exhausted, MAX_STATIC_BYTES);
    }
}
