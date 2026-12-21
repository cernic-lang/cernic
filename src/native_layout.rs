//! Shared addressable layout for native owners and immutable data.
use crate::{aggregate::Types, semantic::Type};
pub(crate) struct Layout {
    pub(crate) offsets: Vec<i32>,
    pub(crate) field_offsets: Vec<i32>,
    pub(crate) starts: Vec<usize>,
    pub(crate) size: u32,
    pub(crate) align_shift: u8,
}
pub(crate) fn layout(ty: Type, structs: Types<'_>) -> Result<Layout, String> {
    if !ty.is_aggregate() {
        let size = match ty {
            ty if ty.is_integer() => ty.integer().expect("integer").bits() / 8,
            Type::Reference { .. } => 8,
            Type::Bool => 1,
            Type::Enum(_) | Type::EnumObservation(_) => 4,
            _ => 0,
        };
        return Ok(Layout {
            offsets: vec![0],
            field_offsets: vec![],
            starts: vec![],
            size,
            align_shift: size.max(1).trailing_zeros() as u8,
        });
    }
    if let Type::Array(a) = ty {
        let a = structs.arrays[a];
        let child = layout(a.element, structs)?;
        let alignment = 1u32 << child.align_shift;
        let size = u32::try_from(a.length)
            .map_err(|_| "array length too large")?
            .checked_mul(child.size)
            .ok_or("array layout too large")?;
        let size = size.max(alignment); // Minimum aligned storage for a zero-extent root/subobject.
        if size > crate::aggregate::MAX_LAYOUT_BYTES {
            return Err("native aggregate layout resource limit exceeded".into());
        }
        let mut offsets = Vec::new();
        for index in 0..a.length {
            let base = u32::try_from(index)
                .map_err(|_| "array index too large")?
                .checked_mul(child.size)
                .ok_or("array offset too large")?;
            for offset in &child.offsets {
                offsets.push(
                    i32::try_from(base)
                        .map_err(|_| "array offset too large")?
                        .checked_add(*offset)
                        .ok_or("array offset too large")?,
                );
            }
        }
        return Ok(Layout {
            offsets,
            field_offsets: vec![],
            starts: vec![],
            size,
            align_shift: child.align_shift,
        });
    }
    let children = structs.children(ty);
    let mut offset = 0u32;
    let mut alignment = 1u32;
    let mut offsets = Vec::new();
    let mut field_offsets = Vec::new();
    let mut starts = Vec::new();
    for ty in &children {
        let child = layout(*ty, structs)?;
        let align = 1u32 << child.align_shift;
        alignment = alignment.max(align);
        offset = offset
            .checked_add(align - 1)
            .ok_or("addressable layout too large")?
            & !(align - 1);
        starts.push(offsets.len());
        field_offsets.push(i32::try_from(offset).map_err(|_| "addressable offset too large")?);
        for child_offset in child.offsets {
            offsets.push(
                i32::try_from(offset)
                    .map_err(|_| "addressable offset too large")?
                    .checked_add(child_offset)
                    .ok_or("addressable offset too large")?,
            );
        }
        offset = offset
            .checked_add(child.size)
            .ok_or("addressable layout too large")?;
    }
    let size = offset
        .max(1)
        .checked_add(alignment - 1)
        .ok_or("addressable layout too large")?
        & !(alignment - 1);
    if size > crate::aggregate::MAX_LAYOUT_BYTES {
        return Err("native aggregate layout resource limit exceeded".into());
    }
    for (index, ty) in children.iter().enumerate() {
        if *ty == Type::Unit {
            field_offsets[index] = field_offsets[index].min((size - 1) as i32);
            offsets[starts[index]] = field_offsets[index];
        }
    }
    Ok(Layout {
        offsets,
        field_offsets,
        starts,
        size,
        align_shift: alignment.trailing_zeros() as u8,
    })
}
