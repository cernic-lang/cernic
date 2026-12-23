//! Typed structural patterns and bounded symbolic coverage. No integer-domain enumeration.
use crate::{
    aggregate::Types,
    ast::Name,
    diagnostics::{Diagnostic, Phase},
    semantic::Type,
    source::Span,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
pub const MAX_NODES: usize = 262_144;
pub const MAX_WORK: usize = 262_144;
pub const MAX_DEPTH: usize = 64;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Value,
    Shared,
    Exclusive,
}
#[derive(Debug, Clone)]
pub struct Syntax {
    pub kind: SyntaxKind,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub enum SyntaxKind {
    Wild,
    Binding(Name, Access),
    Integer(String),
    Boolean(bool),
    Unit,
    Range(String, String),
    Variant {
        nominal: Name,
        variant: Name,
        fields: Fields,
    },
    Struct {
        name: Name,
        fields: Vec<(Name, Syntax)>,
    },
    Array(Vec<Syntax>),
    Or(Vec<Syntax>),
}
#[derive(Debug, Clone)]
pub enum Fields {
    None,
    Positional(Vec<Syntax>),
    Named(Vec<(Name, Syntax)>),
}
impl Syntax {
    pub(crate) fn names(&self) -> Vec<&Name> {
        let mut out = Vec::new();
        let mut pending = vec![self];
        while let Some(p) = pending.pop() {
            match &p.kind {
                SyntaxKind::Binding(n, _) => out.push(n),
                SyntaxKind::Or(ps) => pending.extend(ps.first()),
                _ => pending.extend(p.children().into_iter().rev()),
            }
        }
        out
    }
    pub(crate) fn written_bindings(&self) -> usize {
        let mut count = 0;
        let mut pending = vec![self];
        while let Some(p) = pending.pop() {
            count += usize::from(matches!(p.kind, SyntaxKind::Binding(..)));
            pending.extend(p.children());
        }
        count
    }
    pub(crate) fn children(&self) -> Vec<&Self> {
        match &self.kind {
            SyntaxKind::Variant {
                fields: Fields::Positional(ps),
                ..
            }
            | SyntaxKind::Array(ps)
            | SyntaxKind::Or(ps) => ps.iter().collect(),
            SyntaxKind::Variant {
                fields: Fields::Named(ps),
                ..
            }
            | SyntaxKind::Struct { fields: ps, .. } => ps.iter().map(|(_, p)| p).collect(),
            _ => vec![],
        }
    }
    pub(crate) fn type_names(&self) -> Vec<&Name> {
        let mut out = Vec::new();
        let mut pending = vec![self];
        while let Some(p) = pending.pop() {
            match &p.kind {
                SyntaxKind::Variant { nominal: n, .. } | SyntaxKind::Struct { name: n, .. } => {
                    out.push(n)
                }
                _ => {}
            }
            pending.extend(p.children());
        }
        out
    }
}
#[derive(Debug, Clone)]
pub struct Node {
    pub ty: Type,
    pub kind: Kind,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub enum Kind {
    Any {
        binding: Option<Name>,
        access: Access,
    },
    Interval {
        lo: i128,
        hi: i128,
    },
    Product {
        variant: Option<usize>,
        fields: Vec<Arc<Node>>,
    },
    Or(Vec<Arc<Node>>),
}
#[derive(Debug, Default)]
pub(crate) struct Budget {
    pub used: usize,
}
impl Budget {
    pub(crate) fn charge(&mut self, n: usize, span: Span) -> Result<(), Diagnostic> {
        let next = self
            .used
            .checked_add(n)
            .filter(|n| *n <= MAX_WORK)
            .ok_or_else(|| error(span, "pattern analysis resource limit exceeded (262144)"))?;
        self.used = next;
        Ok(())
    }
}
fn error(s: Span, m: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Phase::Semantic, s, m)
}
fn magnitude(text: &str, ty: Type, span: Span) -> Result<i128, Diagnostic> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |s| (true, s));
    let n = crate::integer::literal_magnitude(digits)
        .map_err(|_| error(span, "invalid or out-of-range integer pattern"))?;
    let n = if negative {
        -i128::from(n)
    } else {
        i128::from(n)
    };
    if ty.integer().is_none_or(|t| !t.contains(n)) {
        return Err(error(
            span,
            "integer pattern is not representable in exact scrutinee type",
        ));
    }
    Ok(n)
}
pub(crate) fn check(
    s: &Syntax,
    ty: Type,
    types: Types<'_>,
    work: &mut Budget,
) -> Result<Arc<Node>, Diagnostic> {
    fn visit(
        s: &Syntax,
        ty: Type,
        types: Types<'_>,
        w: &mut Budget,
        depth: usize,
    ) -> Result<Arc<Node>, Diagnostic> {
        w.charge(1, s.span)?;
        if depth > MAX_DEPTH {
            return Err(error(s.span, "pattern depth resource limit exceeded (64)"));
        }
        let kind = match &s.kind {
            SyntaxKind::Wild => Kind::Any {
                binding: None,
                access: Access::Value,
            },
            SyntaxKind::Binding(n, a) => Kind::Any {
                binding: Some(n.clone()),
                access: *a,
            },
            SyntaxKind::Integer(n) => {
                let n = magnitude(n, ty, s.span)?;
                Kind::Interval { lo: n, hi: n }
            }
            SyntaxKind::Range(a, b) => {
                let lo = magnitude(a, ty, s.span)?;
                let hi = magnitude(b, ty, s.span)?;
                if lo > hi {
                    return Err(error(s.span, "reversed integer pattern range"));
                }
                Kind::Interval { lo, hi }
            }
            SyntaxKind::Boolean(b) => {
                if ty != Type::Bool {
                    return Err(error(s.span, "Boolean pattern requires bool scrutinee"));
                }
                let n = i128::from(*b);
                Kind::Interval { lo: n, hi: n }
            }
            SyntaxKind::Unit => {
                if ty != Type::Unit {
                    return Err(error(s.span, "Unit pattern requires unit scrutinee"));
                }
                Kind::Interval { lo: 0, hi: 0 }
            }
            SyntaxKind::Variant {
                nominal,
                variant,
                fields,
            } => {
                let v = crate::enums::resolve(nominal, variant, types)?;
                if ty != Type::Enum(v.nominal) {
                    return Err(error(s.span, "pattern belongs to a different enum"));
                }
                let decl = v.declaration(types).unwrap();
                let children = match (decl.kind, fields) {
                    (crate::enums::PayloadKind::Fieldless, Fields::None) => vec![],
                    (crate::enums::PayloadKind::Positional, Fields::Positional(ps))
                        if ps.len() == decl.fields.len() =>
                    {
                        ps.iter().collect()
                    }
                    (crate::enums::PayloadKind::Named, Fields::Named(ps)) => {
                        named(ps, &decl.fields, s.span, w)?
                    }
                    _ => {
                        return Err(error(
                            s.span,
                            "pattern form or payload arity does not match variant",
                        ));
                    }
                };
                w.charge(children.len(), s.span)?;
                let fields = children
                    .into_iter()
                    .zip(&decl.fields)
                    .map(|(p, (_, ty))| visit(p, *ty, types, w, depth + 1))
                    .collect::<Result<Vec<_>, _>>()?;
                Kind::Product {
                    variant: Some(v.index),
                    fields,
                }
            }
            SyntaxKind::Struct { name, fields } => {
                let want = crate::semantic::type_name(name, types)?;
                if want != ty || !matches!(ty, Type::Struct(_)) {
                    return Err(error(
                        s.span,
                        "struct pattern requires exact nominal identity",
                    ));
                }
                let Type::Struct(n) = ty else { unreachable!() };
                let decl = &types.structs[n].fields;
                let children = named(fields, decl, s.span, w)?;
                w.charge(children.len(), s.span)?;
                let fields = children
                    .into_iter()
                    .zip(decl)
                    .map(|(p, (_, t))| visit(p, *t, types, w, depth + 1))
                    .collect::<Result<Vec<_>, _>>()?;
                Kind::Product {
                    variant: None,
                    fields,
                }
            }
            SyntaxKind::Array(ps) => {
                let Type::Array(n) = ty else {
                    return Err(error(
                        s.span,
                        "array pattern requires fixed-array scrutinee",
                    ));
                };
                let a = types.arrays[n];
                if ps.len() != a.length {
                    return Err(error(s.span, "array pattern requires exact length"));
                }
                w.charge(ps.len(), s.span)?;
                Kind::Product {
                    variant: None,
                    fields: ps
                        .iter()
                        .map(|p| visit(p, a.element, types, w, depth + 1))
                        .collect::<Result<Vec<_>, _>>()?,
                }
            }
            SyntaxKind::Or(ps) => {
                if ps.len() < 2 {
                    return Err(error(s.span, "alternative pattern requires alternatives"));
                }
                w.charge(ps.len(), s.span)?;
                Kind::Or(
                    ps.iter()
                        .map(|p| visit(p, ty, types, w, depth + 1))
                        .collect::<Result<Vec<_>, _>>()?,
                )
            }
        };
        Ok(Arc::new(Node {
            ty,
            kind,
            span: s.span,
        }))
    }
    let n = visit(s, ty, types, work, 0)?;
    bindings(&n, work)?;
    Ok(n)
}
fn named<'a>(
    ps: &'a [(Name, Syntax)],
    fields: &[(String, Type)],
    span: Span,
    w: &mut Budget,
) -> Result<Vec<&'a Syntax>, Diagnostic> {
    w.charge(fields.len(), span)?;
    let mut out = vec![None; fields.len()];
    for (n, p) in ps {
        w.charge(fields.len(), n.span)?;
        let i = fields
            .iter()
            .position(|(f, _)| *f == n.text)
            .ok_or_else(|| error(n.span, "unknown named pattern field"))?;
        if out[i].replace(p).is_some() {
            return Err(error(n.span, "duplicate named pattern field"));
        }
    }
    out.into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| error(span, "missing named pattern field"))
}
pub(crate) fn bindings(n: &Node, w: &mut Budget) -> Result<Vec<(Name, Type, Access)>, Diagnostic> {
    w.charge(1, n.span)?;
    let out = match &n.kind {
        Kind::Any {
            binding: Some(name),
            access,
        } => vec![(name.clone(), n.ty, *access)],
        Kind::Product { fields, .. } => {
            let mut out = vec![];
            for p in fields {
                let more = bindings(p, w)?;
                w.charge(more.len(), n.span)?;
                out.extend(more);
            }
            out
        }
        Kind::Or(ps) => {
            let first = bindings(&ps[0], w)?;
            let signature = |v: &[(Name, Type, Access)]| {
                v.iter()
                    .map(|(n, t, a)| (n.text.clone(), (*t, *a)))
                    .collect::<BTreeMap<_, _>>()
            };
            let expected = signature(&first);
            for p in &ps[1..] {
                let b = bindings(p, w)?;
                if signature(&b) != expected {
                    return Err(error(
                        p.span,
                        "alternatives require identical binding names, exact types and access modes",
                    ));
                }
            }
            first
        }
        _ => vec![],
    };
    let mut names = BTreeSet::new();
    for (n, _, _) in &out {
        if !names.insert(&n.text) {
            return Err(error(n.span, "duplicate pattern binding"));
        }
    }
    Ok(out)
}
fn any(ty: Type, span: Span) -> Arc<Node> {
    Arc::new(Node {
        ty,
        span,
        kind: Kind::Any {
            binding: None,
            access: Access::Value,
        },
    })
}
#[derive(Clone, Copy)]
enum Constructor {
    Variant(usize),
    Product,
    Interval(i128, i128),
}
fn children(ty: Type, c: Constructor, t: Types<'_>) -> Vec<Type> {
    match (ty, c) {
        (Type::Enum(n), Constructor::Variant(v)) => t.structs[n].variants.as_ref().unwrap()[v]
            .fields
            .iter()
            .map(|(_, t)| *t)
            .collect(),
        (Type::Struct(n), _) => t.structs[n].fields.iter().map(|(_, t)| *t).collect(),
        (Type::Array(n), _) => vec![t.arrays[n].element; t.arrays[n].length],
        _ => vec![],
    }
}
fn arity(ty: Type, c: Constructor, t: Types<'_>) -> usize {
    match (ty, c) {
        (Type::Enum(n), Constructor::Variant(v)) => {
            t.structs[n].variants.as_ref().unwrap()[v].fields.len()
        }
        (Type::Struct(n), _) => t.structs[n].fields.len(),
        (Type::Array(n), _) => t.arrays[n].length,
        _ => 0,
    }
}
fn specialize(
    n: &Arc<Node>,
    c: Constructor,
    t: Types<'_>,
    w: &mut Budget,
) -> Result<Vec<Vec<Arc<Node>>>, Diagnostic> {
    w.charge(1, n.span)?;
    match &n.kind {
        Kind::Any { .. } => {
            w.charge(arity(n.ty, c, t), n.span)?;
            Ok(vec![
                children(n.ty, c, t)
                    .into_iter()
                    .map(|ty| any(ty, n.span))
                    .collect(),
            ])
        }
        Kind::Interval { lo, hi } => Ok(
            if matches!(c,Constructor::Interval(a,b) if lo<=&a&&&b<=hi) {
                vec![vec![]]
            } else {
                vec![]
            },
        ),
        Kind::Product { variant, fields } => {
            if matches!((variant,c),(Some(a),Constructor::Variant(b)) if *a==b)
                || matches!((variant, c), (None, Constructor::Product))
            {
                w.charge(fields.len(), n.span)?;
                Ok(vec![fields.clone()])
            } else {
                Ok(vec![])
            }
        }
        Kind::Or(ps) => {
            let mut out = vec![];
            for p in ps {
                let rows = specialize(p, c, t, w)?;
                w.charge(rows.len(), n.span)?;
                out.extend(rows);
            }
            Ok(out)
        }
    }
}
/// Iterative pattern-matrix specialization: products stay columns; alternatives
/// specialize only the current column. Integer partitions use i128 endpoints,
/// which represent u64::MAX + 1 exactly without target-width overflow.
pub(crate) fn useful(
    previous: &[Arc<Node>],
    candidate: Arc<Node>,
    types: Types<'_>,
    work: &mut Budget,
) -> Result<bool, Diagnostic> {
    let span = candidate.span;
    work.charge(previous.len() + 1, span)?;
    let mut pending = vec![(
        previous.iter().map(|p| vec![p.clone()]).collect::<Vec<_>>(),
        vec![candidate],
    )];
    while let Some((matrix, vector)) = pending.pop() {
        work.charge(1, span)?;
        if matrix.is_empty() {
            return Ok(true);
        }
        if vector.is_empty() {
            continue;
        }
        if matrix
            .iter()
            .any(|r| r.iter().all(|p| matches!(p.kind, Kind::Any { .. })))
        {
            continue;
        }
        let ty = vector[0].ty;
        let constructors = if let Type::Enum(n) = ty {
            let vs = types.structs[n].variants.as_ref().unwrap();
            work.charge(vs.len(), span)?;
            (0..vs.len()).map(Constructor::Variant).collect::<Vec<_>>()
        } else if ty.is_aggregate() {
            vec![Constructor::Product]
        } else {
            let (lo, hi) = if let Some(i) = ty.integer() {
                (i.min(), i.max())
            } else if ty == Type::Bool {
                (0, 1)
            } else if ty == Type::Unit {
                (0, 0)
            } else {
                return Err(error(span, "unsupported pattern coverage type"));
            };
            let mut cuts = BTreeSet::from([lo, hi + 1]);
            let mut scan: Vec<_> = matrix
                .iter()
                .map(|r| r[0].clone())
                .chain(std::iter::once(vector[0].clone()))
                .collect();
            while let Some(n) = scan.pop() {
                work.charge(1, span)?;
                match &n.kind {
                    Kind::Interval { lo, hi } => {
                        work.charge(2, span)?;
                        cuts.insert(*lo);
                        cuts.insert(hi + 1);
                    }
                    Kind::Or(ps) => {
                        work.charge(ps.len(), span)?;
                        scan.extend(ps.iter().cloned());
                    }
                    _ => {}
                }
            }
            work.charge(cuts.len(), span)?;
            let cuts: Vec<_> = cuts.into_iter().collect();
            cuts.windows(2)
                .map(|c| Constructor::Interval(c[0], c[1] - 1))
                .collect()
        };
        for c in constructors {
            let specialized = specialize(&vector[0], c, types, work)?;
            for mut v in specialized {
                work.charge(vector.len() - 1, span)?;
                v.extend_from_slice(&vector[1..]);
                let mut rows = vec![];
                for row in &matrix {
                    for mut r in specialize(&row[0], c, types, work)? {
                        work.charge(row.len() - 1, span)?;
                        r.extend_from_slice(&row[1..]);
                        work.charge(1, span)?;
                        rows.push(r);
                    }
                }
                work.charge(1, span)?;
                pending.push((rows, v));
            }
        }
    }
    Ok(false)
}
pub(crate) fn coverage(
    arms: &[(Arc<Node>, bool)],
    ty: Type,
    types: Types<'_>,
    w: &mut Budget,
    span: Span,
) -> Result<(), Diagnostic> {
    let mut previous = Vec::new();
    for (p, guarded) in arms {
        if !useful(&previous, p.clone(), types, w)? {
            return Err(error(p.span, "unreachable or redundant match arm"));
        }
        if !guarded {
            w.charge(1, p.span)?;
            previous.push(p.clone());
        }
    }
    if useful(&previous, any(ty, span), types, w)? {
        return Err(error(
            span,
            "non-exhaustive match (guarded arms do not guarantee coverage)",
        ));
    }
    Ok(())
}
/// Preserve the established basic AST/protocol when the pattern needs no refinement.
pub(crate) fn legacy(p: &Syntax) -> Option<crate::ast::Pattern> {
    use crate::ast::{Pattern, PatternBindings};
    let name = |p: &Syntax| match &p.kind {
        SyntaxKind::Binding(n, Access::Value) => Some(n.clone()),
        SyntaxKind::Wild => Some(Name {
            text: "_".into(),
            span: p.span,
        }),
        _ => None,
    };
    Some(match &p.kind {
        SyntaxKind::Wild => Pattern::Wildcard(p.span),
        SyntaxKind::Variant {
            nominal,
            variant,
            fields,
        } => Pattern::Variant {
            nominal: nominal.clone(),
            variant: variant.clone(),
            bindings: match fields {
                Fields::None => PatternBindings::Fieldless,
                Fields::Positional(ps) => {
                    PatternBindings::Positional(ps.iter().map(name).collect::<Option<Vec<_>>>()?)
                }
                Fields::Named(ps) => PatternBindings::Named(
                    ps.iter()
                        .map(|(n, p)| Some((n.clone(), name(p)?)))
                        .collect::<Option<Vec<_>>>()?,
                ),
            },
        },
        _ => return None,
    })
}
pub(crate) fn syntax(p: &crate::ast::Pattern) -> Syntax {
    use crate::ast::{Pattern, PatternBindings};
    let binding = |n: &Name| Syntax {
        kind: if n.text == "_" {
            SyntaxKind::Wild
        } else {
            SyntaxKind::Binding(n.clone(), Access::Value)
        },
        span: n.span,
    };
    match p {
        Pattern::Advanced(p) => p.as_ref().clone(),
        Pattern::Wildcard(span) => Syntax {
            kind: SyntaxKind::Wild,
            span: *span,
        },
        Pattern::Variant {
            nominal,
            variant,
            bindings,
        } => Syntax {
            span: nominal.span.through(variant.span),
            kind: SyntaxKind::Variant {
                nominal: nominal.clone(),
                variant: variant.clone(),
                fields: match bindings {
                    PatternBindings::Fieldless => Fields::None,
                    PatternBindings::Positional(ns) => {
                        Fields::Positional(ns.iter().map(binding).collect())
                    }
                    PatternBindings::Named(ns) => {
                        Fields::Named(ns.iter().map(|(n, b)| (n.clone(), binding(b))).collect())
                    }
                },
            },
        },
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantic::{ArrayType, StructType};
    fn at(ty: Type, kind: Kind) -> Arc<Node> {
        Arc::new(Node {
            ty,
            kind,
            span: Span::new(0, 1),
        })
    }
    fn range(t: Type, a: i128, b: i128) -> Arc<Node> {
        at(t, Kind::Interval { lo: a, hi: b })
    }
    #[test]
    fn integer_interval_oracle() {
        for t in [
            Type::I8,
            Type::U8,
            Type::I16,
            Type::U16,
            Type::I32,
            Type::U32,
            Type::I64,
            Type::U64,
        ] {
            let i = t.integer().unwrap();
            let lo = i.min();
            let hi = i.max();
            let split = lo + (hi - lo) / 2;
            let types = Types {
                structs: &[],
                arrays: &[],
            };
            let a = range(t, lo, split);
            let b = range(t, split + 1, hi);
            assert!(
                !useful(
                    &[a.clone(), b.clone()],
                    any(t, Span::new(0, 1)),
                    types,
                    &mut Budget::default()
                )
                .unwrap()
            );
            assert!(
                useful(
                    &[range(t, lo, split - 1), b.clone()],
                    any(t, Span::new(0, 1)),
                    types,
                    &mut Budget::default()
                )
                .unwrap()
            );
            assert!(
                !useful(
                    std::slice::from_ref(&a),
                    range(t, lo, split),
                    types,
                    &mut Budget::default()
                )
                .unwrap()
            );
            assert!(useful(&[a], range(t, split, hi), types, &mut Budget::default()).unwrap());
            assert!(
                coverage(
                    &[(range(t, lo, hi), true)],
                    t,
                    types,
                    &mut Budget::default(),
                    Span::new(0, 1)
                )
                .is_err()
            );
        }
    }
    #[test]
    fn finite_product_oracle() {
        let arrays = [ArrayType {
            element: Type::Bool,
            length: 2,
        }];
        let structs: [StructType; 0] = [];
        let types = Types {
            structs: &structs,
            arrays: &arrays,
        };
        let ty = Type::Array(0);
        let patterns: Vec<_> = (0..9)
            .map(|k| {
                at(
                    ty,
                    Kind::Product {
                        variant: None,
                        fields: [k % 3, k / 3]
                            .into_iter()
                            .map(|n| {
                                if n == 2 {
                                    any(Type::Bool, Span::new(0, 1))
                                } else {
                                    range(Type::Bool, n, n)
                                }
                            })
                            .collect(),
                    },
                )
            })
            .collect();
        for mask in 0..512usize {
            let previous: Vec<_> = patterns
                .iter()
                .enumerate()
                .filter(|(n, _)| mask & (1 << n) != 0)
                .map(|(_, p)| p.clone())
                .collect();
            let covered = |value: usize| {
                (0..9).any(|k| {
                    mask & (1 << k) != 0
                        && (k % 3 == 2 || k % 3 == value % 2)
                        && (k / 3 == 2 || k / 3 == value / 2)
                })
            };
            let expected = (0..4).any(|v| !covered(v));
            assert_eq!(
                useful(
                    &previous,
                    any(ty, Span::new(0, 1)),
                    types,
                    &mut Budget::default()
                )
                .unwrap(),
                expected,
                "mask {mask}"
            );
        }
    }
    #[test]
    fn work_counter_is_transactional() {
        let mut w = Budget::default();
        w.charge(MAX_WORK, Span::new(0, 1)).unwrap();
        assert!(w.charge(1, Span::new(0, 1)).is_err());
        assert_eq!(w.used, MAX_WORK);
        assert!(w.charge(usize::MAX, Span::new(0, 1)).is_err());
        assert_eq!(w.used, MAX_WORK);
    }
}

pub(crate) fn advanced(m: &crate::ast::Match) -> bool {
    m.mutable
        || m.arms
            .iter()
            .any(|a| a.guard.is_some() || matches!(a.pattern, crate::ast::Pattern::Advanced(_)))
}
#[derive(Debug, Clone)]
pub struct RequiredPlan {
    pub arms: Vec<Arc<Node>>,
}
pub(crate) fn required(
    m: &crate::ast::Match,
    ty: Type,
    types: Types<'_>,
    caps: &crate::aggregate::Capabilities,
    w: &mut Budget,
) -> Result<RequiredPlan, Diagnostic> {
    if m.mutable {
        return Err(error(
            m.span,
            "mutable matching is not a required constant expression",
        ));
    }
    let mut arms = Vec::new();
    let mut rows = Vec::new();
    w.charge(m.arms.len(), m.span)?;
    for arm in &m.arms {
        let p = check(&syntax(&arm.pattern), ty, types, w)?;
        for (n, t, a) in bindings(&p, w)? {
            if a != Access::Value {
                return Err(error(
                    n.span,
                    "payload borrowing is not a required constant expression",
                ));
            }
            if !caps.get(t).copy {
                return Err(error(
                    n.span,
                    "read-only matching cannot extract a non-Copy payload",
                ));
            }
        }
        rows.push((p.clone(), arm.guard.is_some()));
        arms.push(p);
    }
    coverage(&rows, ty, types, w, m.span)?;
    Ok(RequiredPlan { arms })
}
pub(crate) fn constant_bindings(
    pattern: &Arc<Node>,
    value: crate::const_eval::ConstValue,
    arena: &crate::constant_values::ValueArena,
    work: &mut Budget,
) -> Result<Option<BTreeMap<String, crate::const_eval::ConstValue>>, Diagnostic> {
    use crate::const_eval::ConstValue as V;
    // An explicit backtracking stack retains written alternative order. Each
    // fork is charged before copying continuation and tentative binding state.
    let mut pending = vec![(vec![(pattern.clone(), value)], BTreeMap::new())];
    while let Some((mut tasks, mut bindings)) = pending.pop() {
        let mut failed = false;
        while let Some((p, v)) = tasks.pop() {
            work.charge(1, p.span)?;
            if p.ty != v.ty() {
                return Err(error(p.span, "constant pattern type mismatch"));
            }
            match &p.kind {
                Kind::Any { binding, .. } => {
                    if let Some(n) = binding {
                        bindings.insert(n.text.clone(), v);
                    }
                }
                Kind::Interval { lo, hi } => {
                    let n = match v {
                        V::Unit => 0,
                        V::Bool(b) => i128::from(b),
                        _ => v.magnitude(p.span)?,
                    };
                    if n < *lo || n > *hi {
                        failed = true;
                        break;
                    }
                }
                Kind::Product { variant, fields } => {
                    if let Some(expected) = variant {
                        let actual = match v {
                            V::Enum(v) | V::EnumPayload { variant: v, .. } => v.index,
                            _ => return Err(error(p.span, "constant enum pattern identity")),
                        };
                        if actual != *expected {
                            failed = true;
                            break;
                        }
                    }
                    let children = arena.children(v);
                    if children.len() != fields.len() {
                        return Err(error(p.span, "constant pattern shape mismatch"));
                    }
                    work.charge(fields.len(), p.span)?;
                    tasks.extend(fields.iter().cloned().zip(children.iter().copied()).rev());
                }
                Kind::Or(choices) => {
                    for choice in choices.iter().rev() {
                        work.charge(tasks.len() + bindings.len() + 1, p.span)?;
                        let mut fork = tasks.clone();
                        fork.push((choice.clone(), v));
                        pending.push((fork, bindings.clone()));
                    }
                    failed = true;
                    break;
                }
            }
        }
        if !failed {
            return Ok(Some(bindings));
        }
    }
    Ok(None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Read,
    Consume,
    Mutable,
}
#[derive(Debug, Clone)]
pub struct Extraction {
    pub path: crate::aggregate::ProjectionPath,
    pub ty: Type,
    pub access: Access,
    pub name: Option<Name>,
}
#[derive(Debug, Clone)]
pub struct RuntimeCase {
    pub pattern: Arc<Node>,
    pub arm: usize,
    pub outputs: Arc<Vec<Extraction>>,
}
#[derive(Debug, Clone)]
pub struct RuntimeArm {
    pub scope: usize,
    pub guard_scope: usize,
    pub locals: Vec<usize>,
    pub guard_locals: Vec<Option<usize>>,
}
#[derive(Debug, Clone)]
pub struct RuntimePlan {
    pub ty: Type,
    pub mode: Mode,
    pub cases: Arc<Vec<RuntimeCase>>,
    pub arms: Vec<RuntimeArm>,
}
/// Alternatives are expanded only under a checked cumulative decision budget.
/// Coverage uses the symbolic matrix above, independently of this bounded
/// runtime decision expansion. No unchecked Cartesian allocation is performed.
pub(crate) fn expand(n: &Arc<Node>, w: &mut Budget) -> Result<Vec<Arc<Node>>, Diagnostic> {
    w.charge(1, n.span)?;
    match &n.kind {
        Kind::Or(ps) => {
            let mut out = Vec::new();
            for p in ps {
                let more = expand(p, w)?;
                w.charge(more.len(), n.span)?;
                out.extend(more);
            }
            Ok(out)
        }
        Kind::Product { variant, fields } => {
            let mut combinations = vec![Vec::new()];
            for field in fields {
                let choices = expand(field, w)?;
                let units = combinations
                    .len()
                    .checked_mul(choices.len())
                    .and_then(|x| x.checked_mul(fields.len() + 1))
                    .ok_or_else(|| error(n.span, "pattern decision expansion overflow"))?;
                w.charge(units, n.span)?;
                let mut next = Vec::new();
                for prefix in combinations {
                    for choice in &choices {
                        let mut row = prefix.clone();
                        row.push(choice.clone());
                        next.push(row);
                    }
                }
                combinations = next;
            }
            Ok(combinations
                .into_iter()
                .map(|fields| {
                    Arc::new(Node {
                        ty: n.ty,
                        span: n.span,
                        kind: Kind::Product {
                            variant: *variant,
                            fields,
                        },
                    })
                })
                .collect())
        }
        _ => Ok(vec![n.clone()]),
    }
}
pub(crate) fn extractions(
    n: &Arc<Node>,
    mode: Mode,
    types: Types<'_>,
    caps: &crate::aggregate::Capabilities,
    w: &mut Budget,
) -> Result<Vec<Extraction>, Diagnostic> {
    use crate::aggregate::{ProjectionPath as Path, ProjectionStep as Step};
    let mut out = Vec::new();
    let mut pending = vec![(n.clone(), Path::EMPTY)];
    while let Some((p, path)) = pending.pop() {
        w.charge(1, p.span)?;
        match &p.kind {
            Kind::Product { variant, fields } => {
                if mode == Mode::Consume
                    && matches!(p.ty,Type::Struct(s) if types.structs[s].destructor.is_some())
                {
                    return Err(error(
                        p.span,
                        "cannot consume-decompose a struct with custom destruction",
                    ));
                }
                w.charge(fields.len(), p.span)?;
                for (i, field) in fields.iter().enumerate().rev() {
                    let step = match p.ty {
                        Type::Enum(n) => Step::Variant {
                            nominal: u16::try_from(n)
                                .map_err(|_| error(p.span, "payload nominal identity overflow"))?,
                            variant: u16::try_from(
                                variant.ok_or_else(|| error(p.span, "missing variant identity"))?,
                            )
                            .map_err(|_| error(p.span, "payload variant identity overflow"))?,
                            component: u16::try_from(i).map_err(|_| {
                                error(p.span, "payload component identity overflow")
                            })?,
                        },
                        Type::Array(_) => Step::Index(i),
                        _ => Step::Field(i),
                    };
                    pending.push((
                        field.clone(),
                        path.append(Path::step(step))
                            .map_err(|m| error(p.span, m))?,
                    ));
                }
            }
            Kind::Any { binding, access } => {
                if mode == Mode::Consume && *access != Access::Value {
                    return Err(error(p.span, "consuming patterns cannot borrow payloads"));
                }
                if *access == Access::Exclusive && mode != Mode::Mutable {
                    return Err(error(
                        p.span,
                        "exclusive payload binding requires match mut",
                    ));
                }
                if mode != Mode::Consume
                    && *access == Access::Value
                    && binding.is_some()
                    && !caps.get(p.ty).copy
                {
                    return Err(error(
                        p.span,
                        "read-only matching cannot extract a non-Copy payload",
                    ));
                }
                if binding.is_some() || mode == Mode::Consume {
                    out.push(Extraction {
                        path,
                        ty: p.ty,
                        access: *access,
                        name: binding.clone(),
                    });
                }
            }
            Kind::Interval { .. } => {
                if mode == Mode::Consume {
                    out.push(Extraction {
                        path,
                        ty: p.ty,
                        access: Access::Value,
                        name: None,
                    });
                }
            }
            Kind::Or(_) => return Err(error(p.span, "unexpanded runtime alternative")),
        }
    }
    Ok(out)
}
pub(crate) fn project(
    mut ty: Type,
    path: crate::aggregate::ProjectionPath,
    types: Types<'_>,
) -> Result<Type, String> {
    for step in path.as_slice() {
        ty = match (*step, ty) {
            (
                crate::aggregate::ProjectionStep::Variant {
                    nominal,
                    variant,
                    component,
                },
                Type::Enum(n),
            ) if usize::from(nominal) == n => types
                .structs
                .get(n)
                .and_then(|s| s.variants.as_ref())
                .and_then(|v| v.get(usize::from(variant)))
                .and_then(|v| v.fields.get(usize::from(component)))
                .map(|(_, t)| *t)
                .ok_or("invalid active payload projection")?,
            (step, ty) => crate::semantic::projected_type(
                ty,
                crate::aggregate::ProjectionPath::step(step),
                types,
            )?,
        };
    }
    Ok(ty)
}
