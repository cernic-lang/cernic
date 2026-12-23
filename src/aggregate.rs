//! Shared aggregate graph, capabilities and projection limits. Validate before expanding layouts
//! or recursive cleanup; these are compiler budgets, not language semantics.
use crate::semantic::{ArrayType, StructType, Type};
pub const MAX_DEPTH: usize = 64;
pub const MAX_COMPONENTS: usize = 1024;
pub const MAX_SUBOBJECTS: usize = 4096;
const MAX_TOTAL_SUBOBJECTS: usize = 65_536;
pub const MAX_LAYOUT_BYTES: u32 = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProjectionStep {
    Variant {
        nominal: u16,
        variant: u16,
        component: u16,
    },
    Field(usize),
    Index(usize),
}
/// A bounded resolved path. Construction and concatenation cannot grow an
/// unbounded provenance domain, even for independently supplied cyclic IR.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectionPath {
    steps: [ProjectionStep; MAX_DEPTH],
    len: usize,
}
impl ProjectionPath {
    pub const EMPTY: Self = Self {
        steps: [ProjectionStep::Field(0); MAX_DEPTH],
        len: 0,
    };
    pub fn single(field: usize) -> Self {
        let mut p = Self::EMPTY;
        p.steps[0] = ProjectionStep::Field(field);
        p.len = 1;
        p
    }
    pub fn step(step: ProjectionStep) -> Self {
        let mut p = Self::EMPTY;
        p.steps[0] = step;
        p.len = 1;
        p
    }
    pub fn index(index: usize) -> Self {
        Self::step(ProjectionStep::Index(index))
    }
    pub fn as_slice(&self) -> &[ProjectionStep] {
        &self.steps[..self.len]
    }
    pub fn is_empty(self) -> bool {
        self.len == 0
    }
    pub fn append(self, tail: Self) -> Result<Self, &'static str> {
        let len = self
            .len
            .checked_add(tail.len)
            .filter(|n| *n <= MAX_DEPTH)
            .ok_or("projection path resource limit exceeded (64)")?;
        let mut result = self;
        result.steps[self.len..len].copy_from_slice(tail.as_slice());
        result.len = len;
        Ok(result)
    }
}
impl TryFrom<&[usize]> for ProjectionPath {
    type Error = &'static str;
    fn try_from(fields: &[usize]) -> Result<Self, Self::Error> {
        if fields.len() > MAX_DEPTH {
            return Err("projection path resource limit exceeded (64)");
        }
        let mut p = Self::EMPTY;
        for (slot, field) in p.steps.iter_mut().zip(fields) {
            *slot = ProjectionStep::Field(*field);
        }
        p.len = fields.len();
        Ok(p)
    }
}
impl std::fmt::Debug for ProjectionPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_slice().fmt(f)
    }
}
impl std::fmt::Display for ProjectionPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for field in self.as_slice() {
            match field {
                ProjectionStep::Variant {
                    nominal,
                    variant,
                    component,
                } => write!(f, ".enum{nominal}.variant{variant}.payload{component}")?,
                ProjectionStep::Field(n) => write!(f, ".field{n}")?,
                ProjectionStep::Index(n) => write!(f, "[{n}]")?,
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Shape {
    pub depth: usize,
    pub components: usize,
    pub subobjects: usize,
}
/// The tables remain separate: nominal IDs and structural IDs are never interchangeable.
#[derive(Clone, Copy)]
pub(crate) struct Types<'a> {
    pub structs: &'a [StructType],
    pub arrays: &'a [ArrayType],
}
impl Types<'_> {
    pub fn has_payload(self, ty: Type) -> bool {
        matches!(ty, Type::Enum(n) if self.structs[n].variants.as_ref().is_some_and(|vs| vs.iter().any(|v| !v.fields.is_empty())))
    }
    pub fn is_compound(self, ty: Type) -> bool {
        ty.is_aggregate() || self.has_payload(ty)
    }
    pub fn index(self, ty: Type) -> Option<usize> {
        match ty {
            Type::Struct(n) | Type::Enum(n) => Some(n),
            Type::Array(n) => Some(self.structs.len() + n),
            _ => None,
        }
    }
    pub fn all(self) -> impl Iterator<Item = Type> {
        (0..self.structs.len())
            .map(|n| {
                if self.structs[n].variants.is_some() {
                    Type::Enum(n)
                } else {
                    Type::Struct(n)
                }
            })
            .chain((0..self.arrays.len()).map(Type::Array))
    }
    pub fn valid(self, ty: Type) -> bool {
        match ty.referent().unwrap_or(ty) {
            Type::Struct(n) => self.structs.get(n).is_some_and(|s| s.variants.is_none()),
            Type::Enum(n) => self.structs.get(n).is_some_and(|s| s.variants.is_some()),
            Type::EnumObservation(_) | Type::EnumSelection(..) => false,
            Type::Array(n) => n < self.arrays.len(),
            _ => true,
        }
    }
    // Called only after graph validation. Repetition is bounded before enumeration.
    pub fn children(self, ty: Type) -> Vec<Type> {
        match ty {
            Type::Struct(n) => self.structs[n].fields.iter().map(|(_, t)| *t).collect(),
            Type::Array(n) => vec![self.arrays[n].element; self.arrays[n].length],
            _ => vec![],
        }
    }
}
pub(crate) fn validate_graph(types: Types<'_>) -> Result<Vec<Shape>, (usize, String)> {
    let count = types
        .structs
        .len()
        .checked_add(types.arrays.len())
        .ok_or((0, "type table resource limit".into()))?;
    if count > MAX_SUBOBJECTS {
        return Err((
            0,
            "aggregate type table resource limit exceeded (4096)".into(),
        ));
    }
    crate::enums::validate(types)?;
    let mut canonical = std::collections::HashSet::new();
    for (index, a) in types.arrays.iter().enumerate() {
        if !canonical.insert((a.element, a.length)) {
            return Err((
                types.structs.len() + index,
                "noncanonical duplicate array type".into(),
            ));
        }
        if a.length >= MAX_SUBOBJECTS {
            return Err((
                types.structs.len() + index,
                "array length resource limit exceeded (4095)".into(),
            ));
        }
    }
    fn visit(
        ty: Type,
        types: Types<'_>,
        state: &mut [u8],
        shapes: &mut [Shape],
        depth: usize,
    ) -> Result<Shape, (usize, String)> {
        if !types.valid(ty) {
            return Err((0, "invalid nominal type or array identity".into()));
        }
        if ty.referent().is_some() {
            return Err((
                0,
                "reference fields or array elements are unsupported".into(),
            ));
        }
        let Some(id) = types.index(ty) else {
            return Ok(Shape {
                depth: 0,
                components: 1,
                subobjects: 1,
            });
        };
        if let Type::Enum(n) = ty
            && types.structs[n]
                .variants
                .as_ref()
                .unwrap()
                .iter()
                .all(|v| v.fields.is_empty())
        {
            let shape = Shape {
                depth: 0,
                components: 1,
                subobjects: 1,
            };
            shapes[id] = shape;
            state[id] = 2;
            return Ok(shape);
        }
        if state[id] == 1 {
            return Err((id, "recursive by-value type dependency".into()));
        }
        if state[id] == 2 {
            return Ok(shapes[id]);
        }
        if depth >= MAX_DEPTH {
            return Err((
                id,
                "aggregate dependency depth resource limit exceeded (64)".into(),
            ));
        }
        state[id] = 1;
        if let Type::Enum(n) = ty {
            let mut shape = Shape {
                depth: 1,
                components: 1,
                subobjects: 1,
            };
            for variant in types.structs[n].variants.as_ref().unwrap() {
                let mut components = 1usize;
                for (_, child) in &variant.fields {
                    let child = visit(*child, types, state, shapes, depth + 1)?;
                    shape.depth = shape.depth.max(child.depth + 1);
                    components = components
                        .checked_add(child.components)
                        .filter(|n| *n <= MAX_COMPONENTS)
                        .ok_or((
                            id,
                            "aggregate component resource limit exceeded (1024)".into(),
                        ))?;
                    shape.subobjects = shape
                        .subobjects
                        .checked_add(child.subobjects)
                        .filter(|n| *n <= MAX_SUBOBJECTS)
                        .ok_or((
                            id,
                            "enum alternative expansion resource limit exceeded (4096)".into(),
                        ))?;
                }
                shape.components = shape.components.max(components);
            }
            if shape.depth > MAX_DEPTH {
                return Err((
                    id,
                    "aggregate dependency depth resource limit exceeded (64)".into(),
                ));
            }
            state[id] = 2;
            shapes[id] = shape;
            return Ok(shape);
        }
        let mut shape = Shape {
            depth: 1,
            components: 0,
            subobjects: 1,
        };
        let children: Vec<(Type, usize)> = match ty {
            Type::Struct(n) => types.structs[n]
                .fields
                .iter()
                .map(|(_, t)| (*t, 1))
                .collect(),
            Type::Array(n) => vec![(types.arrays[n].element, types.arrays[n].length)],
            _ => unreachable!(),
        };
        for (child, repeats) in children {
            let child = visit(child, types, state, shapes, depth + 1)?;
            shape.depth = shape.depth.max(child.depth + 1);
            shape.components = child
                .components
                .checked_mul(repeats)
                .and_then(|n| shape.components.checked_add(n))
                .filter(|n| *n <= MAX_COMPONENTS)
                .ok_or((
                    id,
                    "aggregate component resource limit exceeded (1024, including unit)".into(),
                ))?;
            shape.subobjects = child
                .subobjects
                .checked_mul(repeats)
                .and_then(|n| shape.subobjects.checked_add(n))
                .filter(|n| *n <= MAX_SUBOBJECTS)
                .ok_or((
                    id,
                    "aggregate subobject resource limit exceeded (4096)".into(),
                ))?;
        }
        if shape.depth > MAX_DEPTH {
            return Err((
                id,
                "aggregate dependency depth resource limit exceeded (64)".into(),
            ));
        }
        state[id] = 2;
        shapes[id] = shape;
        Ok(shape)
    }
    let mut state = vec![0; count];
    let mut shapes = vec![Shape::default(); count];
    let mut total = 0usize;
    for ty in types.all() {
        let s = visit(ty, types, &mut state, &mut shapes, 0)?;
        total = total
            .checked_add(s.subobjects)
            .filter(|n| *n <= MAX_TOTAL_SUBOBJECTS)
            .ok_or((
                0,
                "total aggregate expansion resource limit exceeded (65536)".into(),
            ))?;
    }
    Ok(shapes)
}
pub(crate) fn validate_signature(
    parameters: &[Type],
    result: Type,
    shapes: &[Shape],
    types: Types<'_>,
) -> Result<(), &'static str> {
    let mut count = 0usize;
    for ty in parameters.iter().chain(std::iter::once(&result)) {
        if !types.valid(*ty) {
            return Err("invalid nominal type or array identity");
        }
        let n = types.index(*ty).map_or(1, |i| shapes[i].components.max(1));
        count = count
            .checked_add(n)
            .filter(|n| *n <= MAX_COMPONENTS)
            .ok_or("expanded function component resource limit exceeded (1024)")?;
    }
    Ok(())
}
/// Derived only from a validated acyclic graph, never serialized in raw IR.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct TypeCapabilities {
    pub copy: bool,
    pub needs_drop: bool,
    /// Typed constant materialization is independent of copying an existing owner.
    pub materialize: bool,
}
#[derive(Debug, Clone)]
pub(crate) struct Capabilities {
    nominal_count: usize,
    aggregates: Vec<TypeCapabilities>,
}
impl Capabilities {
    pub fn get(&self, ty: Type) -> TypeCapabilities {
        match ty {
            Type::Struct(n) | Type::Enum(n) => self.aggregates[n],
            Type::Array(n) => self.aggregates[self.nominal_count + n],
            Type::Reference { mutable, .. } => TypeCapabilities {
                copy: !mutable,
                needs_drop: false,
                materialize: false,
            },
            Type::EnumObservation(_) | Type::EnumSelection(..) => TypeCapabilities {
                copy: true,
                needs_drop: false,
                materialize: false,
            },
            _ => TypeCapabilities {
                copy: true,
                needs_drop: false,
                materialize: true,
            },
        }
    }
    pub fn materialization_error(&self, mut ty: Type, types: Types<'_>) -> Option<String> {
        if self.get(ty).materialize {
            return None;
        }
        let mut path = Vec::new();
        loop {
            match ty {
                Type::Enum(id) => {
                    let s = &types.structs[id];
                    let (variant, name, child) = s
                        .variants
                        .as_ref()
                        .unwrap()
                        .iter()
                        .flat_map(|v| v.fields.iter().map(move |(name, ty)| (&v.name, name, *ty)))
                        .find(|(_, _, child)| !self.get(*child).materialize)
                        .expect("ineligible enum payload");
                    path.push(format!("payload '{}::{variant}.{name}'", s.name));
                    ty = child;
                }
                Type::Struct(id) => {
                    let s = &types.structs[id];
                    if s.destructor.is_some() {
                        path.push(format!("type '{}' has custom destruction", s.name));
                        break;
                    }
                    let (name, child) = s
                        .fields
                        .iter()
                        .find(|(_, child)| !self.get(*child).materialize)
                        .expect("ineligible structural child");
                    path.push(format!("field '{}.{name}'", s.name));
                    ty = *child;
                }
                Type::Array(id) => {
                    path.push("array element".into());
                    ty = types.arrays[id].element;
                }
                _ => {
                    path.push("reference values are unsupported".into());
                    break;
                }
            }
        }
        Some(format!(
            "ineligible constant materialization type: {}",
            path.join(" -> ")
        ))
    }
    /// Call after graph validation and after all destructor associations are known.
    pub fn derive(types: Types<'_>) -> Result<Self, (usize, String)> {
        fn visit(
            ty: Type,
            types: Types<'_>,
            memo: &mut [Option<TypeCapabilities>],
        ) -> Result<TypeCapabilities, (usize, String)> {
            let Some(id) = types.index(ty) else {
                return Ok(TypeCapabilities {
                    copy: !matches!(ty, Type::Reference { mutable: true, .. }),
                    needs_drop: false,
                    materialize: ty.referent().is_none(),
                });
            };
            if let Some(caps) = memo[id] {
                return Ok(caps);
            }
            let caps = match ty {
                Type::Enum(n) => {
                    let s = &types.structs[n];
                    let mut caps = TypeCapabilities {
                        copy: s.copy,
                        needs_drop: false,
                        materialize: true,
                    };
                    for variant in s.variants.as_ref().unwrap() {
                        for (_, ty) in &variant.fields {
                            let child = visit(*ty, types, memo)?;
                            if s.copy && !child.copy {
                                return Err((
                                    n,
                                    "Copy enum has a non-Copy payload component".into(),
                                ));
                            }
                            caps.needs_drop |= child.needs_drop;
                            caps.materialize &= child.materialize;
                        }
                    }
                    caps
                }
                Type::Array(n) => {
                    let a = types.arrays[n];
                    let child = visit(a.element, types, memo)?;
                    TypeCapabilities {
                        copy: child.copy,
                        needs_drop: a.length != 0 && child.needs_drop,
                        materialize: child.materialize,
                    }
                }
                Type::Struct(n) => {
                    let s = &types.structs[n];
                    if s.copy && s.destructor.is_some() {
                        return Err((n, "Copy declaration cannot have a custom destructor".into()));
                    }
                    let mut needs_drop = s.destructor.is_some();
                    let mut materialize = s.destructor.is_none();
                    for (name, ty) in &s.fields {
                        let child = visit(*ty, types, memo)?;
                        if s.copy && !child.copy {
                            return Err((
                                n,
                                format!("Copy declaration has non-Copy field '{name}'"),
                            ));
                        }
                        needs_drop |= child.needs_drop;
                        materialize &= child.materialize;
                    }
                    TypeCapabilities {
                        copy: s.copy,
                        needs_drop,
                        materialize,
                    }
                }
                _ => unreachable!(),
            };
            debug_assert!(!caps.copy || !caps.needs_drop);
            memo[id] = Some(caps);
            Ok(caps)
        }
        let mut memo = vec![None; types.structs.len() + types.arrays.len()];
        for ty in types.all() {
            visit(ty, types, &mut memo)?;
        }
        Ok(Self {
            nominal_count: types.structs.len(),
            aggregates: memo.into_iter().map(Option::unwrap).collect(),
        })
    }
}
