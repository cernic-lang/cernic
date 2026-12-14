//! Shared nominal graph and projection limits. Validate before expanding layouts
//! or recursive cleanup; these are compiler budgets, not language semantics.
use crate::semantic::{StructType, Type};
pub const MAX_DEPTH: usize = 64;
pub const MAX_COMPONENTS: usize = 1024;
pub const MAX_SUBOBJECTS: usize = 4096;
const MAX_TOTAL_SUBOBJECTS: usize = 65_536;
pub const MAX_LAYOUT_BYTES: u32 = 1_048_576;

/// A bounded resolved path. Construction and concatenation cannot grow an
/// unbounded provenance domain, even for independently supplied cyclic IR.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectionPath {
    steps: [usize; MAX_DEPTH],
    len: usize,
}
impl ProjectionPath {
    pub const EMPTY: Self = Self {
        steps: [0; MAX_DEPTH],
        len: 0,
    };
    pub fn single(field: usize) -> Self {
        let mut p = Self::EMPTY;
        p.steps[0] = field;
        p.len = 1;
        p
    }
    pub fn as_slice(&self) -> &[usize] {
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
        p.steps[..fields.len()].copy_from_slice(fields);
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
            write!(f, ".field{field}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Shape {
    pub depth: usize,
    pub components: usize,
    subobjects: usize,
}
pub(crate) fn validate_graph(structs: &[StructType]) -> Result<Vec<Shape>, (usize, String)> {
    if structs.len() > MAX_SUBOBJECTS {
        return Err((0, "nominal type resource limit exceeded (4096)".into()));
    }
    fn visit(
        id: usize,
        structs: &[StructType],
        state: &mut [u8],
        shapes: &mut [Shape],
        stack: &mut Vec<usize>,
    ) -> Result<Shape, (usize, String)> {
        if state[id] == 2 {
            return Ok(shapes[id]);
        }
        if state[id] == 1 {
            return Err((
                id,
                format!(
                    "recursive by-value type dependency involving '{}'",
                    structs[id].name
                ),
            ));
        }
        if stack.len() >= MAX_DEPTH {
            return Err((
                id,
                "aggregate dependency depth resource limit exceeded (64)".into(),
            ));
        }
        state[id] = 1;
        stack.push(id);
        let mut shape = Shape {
            depth: 1,
            components: 0,
            subobjects: 1,
        };
        for (_, ty) in &structs[id].fields {
            let child = match ty {
                Type::Struct(child) if *child < structs.len() => {
                    visit(*child, structs, state, shapes, stack)?
                }
                Type::Struct(_) => return Err((id, "invalid nominal field type identity".into())),
                Type::Reference { .. } => {
                    return Err((id, "reference fields are unsupported".into()));
                }
                _ => Shape {
                    depth: 0,
                    components: 1,
                    subobjects: 1,
                },
            };
            shape.depth = shape.depth.max(child.depth + 1);
            shape.components = shape
                .components
                .checked_add(child.components)
                .filter(|n| *n <= MAX_COMPONENTS)
                .ok_or((
                    id,
                    "aggregate component resource limit exceeded (1024, including unit)".into(),
                ))?;
            shape.subobjects = shape
                .subobjects
                .checked_add(child.subobjects)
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
        stack.pop();
        state[id] = 2;
        shapes[id] = shape;
        Ok(shape)
    }
    let mut shapes = vec![Shape::default(); structs.len()];
    let mut state = vec![0; structs.len()];
    let mut total = 0usize;
    for id in 0..structs.len() {
        let shape = visit(id, structs, &mut state, &mut shapes, &mut Vec::new())?;
        total = total
            .checked_add(shape.subobjects)
            .filter(|n| *n <= MAX_TOTAL_SUBOBJECTS)
            .ok_or((
                id,
                "total aggregate expansion resource limit exceeded (65536)".into(),
            ))?;
    }
    Ok(shapes)
}
pub(crate) fn validate_signature(
    parameters: &[Type],
    result: Type,
    shapes: &[Shape],
) -> Result<(), &'static str> {
    let mut count = 0usize;
    for ty in parameters.iter().chain(std::iter::once(&result)) {
        let n = if let Type::Struct(id) = ty {
            shapes.get(*id).ok_or("invalid nominal type")?.components
        } else {
            1
        };
        count = count
            .checked_add(n)
            .filter(|n| *n <= MAX_COMPONENTS)
            .ok_or("expanded function component resource limit exceeded (1024)")?;
    }
    Ok(())
}
pub(crate) fn needs_drop(ty: Type, structs: &[StructType]) -> bool {
    let Type::Struct(root) = ty else {
        return false;
    };
    let mut pending = vec![root];
    let mut visited = vec![false; structs.len()];
    while let Some(id) = pending.pop() {
        if visited[id] {
            continue;
        }
        visited[id] = true;
        if structs[id].destructor.is_some() {
            return true;
        }
        pending.extend(structs[id].fields.iter().filter_map(|(_, ty)| {
            if let Type::Struct(s) = ty {
                Some(*s)
            } else {
                None
            }
        }));
    }
    false
}
