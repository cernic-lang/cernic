//! Bounded mixed type/value prerequisites; nominal identity precedes shape formation.
use crate::{
    aggregate::{self, Capabilities, Types},
    ast::*,
    const_eval::{self, Budget, ConstValue},
    constant_values::{self, ValueArena},
    diagnostics::{Diagnostic, Phase},
    semantic::{self, ArrayType, Resolution, StructType, Type},
    source::Span,
};
use std::collections::HashMap;
pub(crate) const MAX_DECLARATIONS: usize = 4096;
pub(crate) const MAX_EDGES: usize = 16384;
pub(crate) const MAX_DEFAULTS: usize = 4096;
const MAX_PREREQUISITES: usize = 32768;
#[derive(Debug, Clone)]
pub struct NamedConstant {
    pub name: String,
    pub ty: Type,
    pub value: ConstValue,
    pub declaration: Span,
}
#[derive(Debug, Clone)]
pub(crate) struct EvaluatedStatic {
    pub name: String,
    pub ty: Type,
    pub value: ConstValue,
    pub declaration: Span,
}
fn error(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Phase::Semantic, span, message)
}
pub(crate) fn constant_id(n: &Name, uses: &HashMap<Span, Resolution>) -> Result<usize, Diagnostic> {
    match uses.get(&n.span) {
        Some(Resolution::Constant(id)) => Ok(*id),
        Some(Resolution::Static(_)) => Err(error(
            n.span,
            "direct static value reads are unsupported in required expressions",
        )),
        Some(Resolution::Local(_) | Resolution::Declaration(_)) => Err(error(
            n.span,
            format!(
                "runtime-dependent binding '{}' is ineligible in required constants",
                n.text
            ),
        )),
        Some(Resolution::Function(_)) => Err(error(
            n.span,
            format!("function identity '{}' is not a constant value", n.text),
        )),
        _ => Err(error(
            n.span,
            format!("runtime-dependent or unresolved constant name '{}'", n.text),
        )),
    }
}

pub(crate) struct Prepared {
    pub named: Vec<NamedConstant>,
    pub statics: Vec<EvaluatedStatic>,
    pub defaults: HashMap<(usize, usize), ConstValue>,
    pub arena: ValueArena,
    pub structs: Vec<StructType>,
    pub arrays: Vec<ArrayType>,
    pub integers: HashMap<Span, usize>,
    pub annotations: HashMap<Span, Type>,
}
struct Formation<'a> {
    uses: &'a HashMap<Span, Resolution>,
    values: Vec<Option<ConstValue>>,
    out: Prepared,
    budget: Budget,
    caps: Option<Capabilities>,
    formation_work: usize,
    declared_work: usize,
}
impl Formation<'_> {
    fn types(&self) -> Types<'_> {
        Types {
            structs: &self.out.structs,
            arrays: &self.out.arrays,
        }
    }
    fn refresh(&mut self, span: Span) -> Result<(), Diagnostic> {
        if self.caps.is_some() {
            return Ok(());
        }
        for work in [self.out.structs.len(), self.out.arrays.len()]
            .into_iter()
            .chain(self.out.structs.iter().map(|s| s.fields.len()))
            .chain(
                self.out
                    .structs
                    .iter()
                    .map(|s| s.variants.as_ref().map_or(0, Vec::len)),
            )
            .chain(
                self.out
                    .structs
                    .iter()
                    .flat_map(|s| s.variants.iter().flatten())
                    .map(|v| v.fields.len()),
            )
        {
            constant_values::charge(
                &mut self.formation_work,
                work,
                const_eval::MAX_WORK,
                span,
                "aggregate type formation work",
            )?;
        }
        aggregate::validate_graph(self.types()).map_err(|(_, message)| error(span, message))?;
        self.caps =
            Some(Capabilities::derive(self.types()).map_err(|(_, message)| error(span, message))?);
        Ok(())
    }
    fn evaluate(&mut self, expr: &Expr, ty: Option<Type>) -> Result<ConstValue, Diagnostic> {
        self.refresh(expr.span)?;
        let resolve = |name: &Name| {
            self.values[constant_id(name, self.uses)?]
                .ok_or_else(|| error(name.span, "constant dependency has no evaluated value"))
        };
        const_eval::evaluate_in(
            expr,
            ty,
            &mut self.budget,
            &resolve,
            &mut const_eval::Context {
                types: Types {
                    structs: &self.out.structs,
                    arrays: &self.out.arrays,
                },
                caps: self.caps.as_ref().expect("validated types"),
                arena: &mut self.out.arena,
                defaults: &self.out.defaults,
            },
        )
    }
    fn integer(&mut self, expr: &Expr) -> Result<usize, Diagnostic> {
        if let Some(value) = self.out.integers.get(&expr.span) {
            return Ok(*value);
        }
        let value = self.evaluate(expr, None)?;
        let value = const_eval::integer_result(value, expr.span)?;
        self.out.integers.insert(expr.span, value);
        Ok(value)
    }
    fn annotation(&mut self, annotation: &TypeAnnotation) -> Result<Type, Diagnostic> {
        if let Some(ty) = self.out.annotations.get(&annotation.span) {
            return Ok(*ty);
        }
        let ty = match &annotation.kind {
            TypeAnnotationKind::Named(n) => semantic::type_name(n, self.types())?,
            TypeAnnotationKind::Reference { base, mutable } => {
                self.annotation(base)?.reference(*mutable).ok_or_else(|| {
                    error(annotation.span, "references to references are unsupported")
                })?
            }
            TypeAnnotationKind::Array { element, length } => {
                let element = self.annotation(element)?;
                let length = self.integer(length)?;
                if length >= aggregate::MAX_SUBOBJECTS {
                    return Err(error(
                        annotation.span,
                        "array length resource limit exceeded (4095)",
                    ));
                }
                constant_values::charge(
                    &mut self.formation_work,
                    self.out.arrays.len() + 1,
                    const_eval::MAX_WORK,
                    annotation.span,
                    "aggregate type formation work",
                )?;
                let array = ArrayType { element, length };
                if let Some(id) = self.out.arrays.iter().position(|a| *a == array) {
                    Type::Array(id)
                } else {
                    if self.out.arrays.len() + self.out.structs.len() >= aggregate::MAX_SUBOBJECTS {
                        return Err(error(
                            annotation.span,
                            "aggregate type table resource limit exceeded (4096)",
                        ));
                    }
                    self.out.arrays.push(array);
                    self.caps = None;
                    Type::Array(self.out.arrays.len() - 1)
                }
            }
        };
        self.out.annotations.insert(annotation.span, ty);
        Ok(ty)
    }
}
struct Discovery<'a> {
    uses: &'a HashMap<Span, Resolution>,
    nominal: &'a HashMap<String, usize>,
    constant_count: usize,
    declarations: &'a [Struct],
    default_ids: &'a HashMap<(usize, usize), usize>,
    references: usize,
    prerequisites: usize,
    budget: &'a mut Budget,
}
impl Discovery<'_> {
    fn edge(&mut self, edges: &mut Vec<usize>, id: usize, span: Span) -> Result<(), Diagnostic> {
        self.budget.charge(span)?;
        if id < self.constant_count {
            constant_values::charge(
                &mut self.references,
                1,
                MAX_EDGES,
                span,
                "constant dependency edge",
            )?;
        }
        constant_values::charge(
            &mut self.prerequisites,
            1,
            MAX_PREREQUISITES,
            span,
            "mixed dependency edge",
        )?;
        edges.push(id);
        Ok(())
    }
    fn expression(&mut self, e: &Expr, edges: &mut Vec<usize>) -> Result<(), Diagnostic> {
        for name in const_eval::validate(e, self.budget)? {
            if matches!(self.uses.get(&name.span), Some(Resolution::Pattern(_))) {
                continue;
            }
            self.edge(edges, constant_id(name, self.uses)?, name.span)?;
        }
        let mut pending = vec![e];
        while let Some(e) = pending.pop() {
            if let ExprKind::Match(m) = &e.kind {
                for arm in &m.arms {
                    if let crate::ast::Pattern::Variant { nominal, .. } = &arm.pattern {
                        let id = self
                            .nominal
                            .get(&nominal.text)
                            .ok_or_else(|| error(nominal.span, "unknown enum pattern type"))?;
                        self.edge(edges, self.constant_count + id, nominal.span)?;
                    }
                }
            }
            if let ExprKind::Variant { nominal: name, .. } = &e.kind {
                let id = self
                    .nominal
                    .get(&name.text)
                    .ok_or_else(|| error(name.span, "unknown enum type"))?;
                self.edge(edges, self.constant_count + id, name.span)?;
            }
            if let ExprKind::Construct { name, fields } = &e.kind {
                let id = self
                    .nominal
                    .get(&name.text)
                    .ok_or_else(|| error(name.span, "construction requires a struct type"))?;
                self.edge(edges, self.constant_count + id, name.span)?;
                let written: std::collections::HashSet<_> =
                    fields.iter().map(|(n, _)| n.text.as_str()).collect();
                for (field, declaration) in self.declarations[*id].fields.iter().enumerate() {
                    self.budget.charge(e.span)?;
                    if !written.contains(declaration.name.text.as_str())
                        && let Some(default) = self.default_ids.get(&(*id, field))
                    {
                        self.edge(edges, *default, e.span)?;
                    }
                }
            }
            pending.extend(e.children().into_iter().rev());
        }
        Ok(())
    }
    fn annotation(
        &mut self,
        ty: &TypeAnnotation,
        edges: &mut Vec<usize>,
    ) -> Result<(), Diagnostic> {
        match &ty.kind {
            TypeAnnotationKind::Named(n) => {
                if let Some(id) = self.nominal.get(&n.text) {
                    self.edge(edges, self.constant_count + id, n.span)?;
                }
            }
            TypeAnnotationKind::Reference { base, .. } => self.annotation(base, edges)?,
            TypeAnnotationKind::Array { element, length } => {
                self.annotation(element, edges)?;
                self.expression(length, edges)?;
            }
        }
        Ok(())
    }
}
pub(crate) fn evaluate(
    p: &Program,
    uses: &HashMap<Span, Resolution>,
) -> Result<Prepared, Diagnostic> {
    if p.constants.len() > MAX_DECLARATIONS {
        return Err(error(
            Span::new(0, 0),
            "constant declaration resource limit exceeded (4096)",
        ));
    }
    if p.structs.len() > aggregate::MAX_SUBOBJECTS {
        return Err(error(
            Span::new(0, 0),
            "aggregate type table resource limit exceeded (4096)",
        ));
    }
    let mut variant_total = 0;
    for declaration in &p.structs {
        if let Some(variants) = &declaration.variants {
            if variants.is_empty() || variants.len() > crate::enums::MAX_VARIANTS {
                return Err(error(
                    declaration.name.span,
                    "enum variant count must be in 1..=4096",
                ));
            }
            constant_values::charge(
                &mut variant_total,
                variants.len(),
                crate::enums::MAX_TOTAL_VARIANTS,
                declaration.name.span,
                "cumulative enum variant declarations",
            )?;
        }
    }
    let mut nominal = HashMap::new();
    let mut structs = Vec::new();
    for declaration in &p.structs {
        if matches!(
            declaration.name.text.as_str(),
            "i8" | "u8" | "i16" | "u16" | "i32" | "i64" | "u32" | "u64" | "bool" | "unit"
        ) || nominal
            .insert(declaration.name.text.clone(), structs.len())
            .is_some()
        {
            return Err(error(
                declaration.name.span,
                "duplicate or reserved nominal type name",
            ));
        }
        if declaration.fields.is_empty() && declaration.variants.is_none() {
            return Err(error(
                declaration.name.span,
                "empty structs are unsupported",
            ));
        }
        structs.push(StructType {
            variants: declaration
                .variants
                .as_ref()
                .map(|v| v.iter().map(|n| n.name.text.clone().into()).collect()),
            copy: declaration.copy,
            destructor: None,
            name: declaration.name.text.clone(),
            fields: Vec::new(),
        });
    }
    for (id, f) in p.functions.iter().enumerate() {
        if let Some(target) = &f.destructor {
            let s = nominal.get(&target.text).ok_or_else(|| {
                error(
                    target.span,
                    if matches!(
                        target.text.as_str(),
                        "i8" | "u8"
                            | "i16"
                            | "u16"
                            | "i32"
                            | "i64"
                            | "u32"
                            | "u64"
                            | "bool"
                            | "unit"
                    ) {
                        "destructor requires a nominal struct type".into()
                    } else {
                        format!("unknown or unsupported type '{}'", target.text)
                    },
                )
            })?;
            if structs[*s].variants.is_some() {
                return Err(error(
                    target.span,
                    "custom enum destructors are unsupported",
                ));
            }
            if structs[*s].destructor.replace(id).is_some() {
                return Err(error(target.span, "duplicate destructor declaration"));
            }
        }
    }
    let count = p.constants.len();
    let mut budget = Budget::default();
    // Defaults are separate tasks: completing a nominal shape never requires
    // evaluating all its defaults. Only omitted constructor fields add such edges.
    let default_base = count + structs.len();
    let mut defaults = Vec::new();
    let mut default_ids = HashMap::new();
    for (nominal, declaration) in p.structs.iter().enumerate() {
        for (field, declaration) in declaration.fields.iter().enumerate() {
            budget.charge(declaration.name.span)?;
            if declaration.default.is_some() {
                if defaults.len() == MAX_DEFAULTS {
                    return Err(error(
                        declaration.name.span,
                        "field default declaration resource limit exceeded (4096)",
                    ));
                }
                default_ids.insert((nominal, field), default_base + defaults.len());
                defaults.push((nominal, field));
            }
        }
    }
    if p.statics.len() > crate::static_data::MAX_STATICS {
        return Err(error(
            Span::new(0, 0),
            "static declaration resource limit exceeded (4096)",
        ));
    }
    let static_base = default_base + defaults.len();
    let mut edges = vec![Vec::new(); static_base + p.statics.len()];
    let mut type_edges = vec![0usize; edges.len()];
    let spans: Vec<_> = p
        .constants
        .iter()
        .map(|c| c.name.span)
        .chain(p.structs.iter().map(|s| s.name.span))
        .chain(
            defaults
                .iter()
                .map(|&(s, f)| p.structs[s].fields[f].name.span),
        )
        .chain(p.statics.iter().map(|s| s.name.span))
        .collect();
    // Format only the bounded diagnostic path, rather than duplicating a possibly
    // long nominal name for every default in an otherwise valid compilation.
    let node_name = |id: usize| {
        if id < count {
            p.constants[id].name.text.clone()
        } else if id < default_base {
            p.structs[id - count].name.text.clone()
        } else if id >= static_base {
            p.statics[id - static_base].name.text.clone()
        } else {
            let (s, f) = defaults[id - default_base];
            format!(
                "{}.{}",
                p.structs[s].name.text, p.structs[s].fields[f].name.text
            )
        }
    };
    let mut discovery = Discovery {
        uses,
        nominal: &nominal,
        constant_count: count,
        declarations: &p.structs,
        default_ids: &default_ids,
        references: 0,
        prerequisites: 0,
        budget: &mut budget,
    };
    for (id, c) in p.constants.iter().enumerate() {
        discovery.budget.charge(c.span)?;
        discovery.annotation(&c.ty, &mut edges[id])?;
        type_edges[id] = edges[id].len();
        discovery.expression(&c.value, &mut edges[id])?;
    }
    for (id, s) in p.structs.iter().enumerate() {
        discovery.budget.charge(s.name.span)?;
        for field in s
            .fields
            .iter()
            .chain(s.variants.iter().flatten().flat_map(|v| &v.fields))
        {
            discovery.annotation(&field.ty, &mut edges[count + id])?;
        }
    }
    for (id, &(s, f)) in defaults.iter().enumerate() {
        let field = &p.structs[s].fields[f];
        let edges = &mut edges[default_base + id];
        discovery.annotation(&field.ty, edges)?;
        type_edges[default_base + id] = edges.len();
        discovery.expression(field.default.as_ref().unwrap(), edges)?;
    }
    // Nominal IDs do not require complete shapes. Only actual shape/value
    // prerequisites become edges, including zero-length and skipped operands.
    for (id, s) in p.statics.iter().enumerate() {
        discovery.budget.charge(s.span)?;
        discovery.annotation(&s.ty, &mut edges[static_base + id])?;
        discovery.expression(&s.value, &mut edges[static_base + id])?;
    }
    let mut state = vec![0u8; edges.len()];
    let mut order = Vec::new();
    for root in 0..edges.len() {
        budget.charge(spans[root])?;
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        let mut stack = vec![(root, 0usize)];
        while let Some((id, next)) = stack.last_mut() {
            budget.charge(spans[*id])?;
            if let Some(&dependency) = edges[*id].get(*next) {
                *next += 1;
                match state[dependency] {
                    0 => {
                        state[dependency] = 1;
                        stack.push((dependency, 0));
                    }
                    1 => {
                        let start = stack
                            .iter()
                            .position(|(n, _)| *n == dependency)
                            .expect("active dependency");
                        let cycle = &stack[start..];
                        let label = if cycle.iter().any(|(n, _)| *n >= default_base) {
                            "mixed type/value/default dependency cycle"
                        } else if cycle.iter().all(|(n, _)| *n >= count) {
                            "recursive by-value type dependency"
                        } else if cycle
                            .iter()
                            .any(|(n, next)| *n >= count || next.saturating_sub(1) < type_edges[*n])
                        {
                            "mixed type/value dependency cycle"
                        } else {
                            "constant dependency cycle"
                        };
                        let mut path: Vec<_> =
                            cycle.iter().take(16).map(|(n, _)| node_name(*n)).collect();
                        if cycle.len() > 16 {
                            path.push("...".into());
                        }
                        path.push(node_name(dependency));
                        return Err(error(
                            spans[dependency],
                            format!("{label}: {}", path.join(" -> ")),
                        ));
                    }
                    _ => {}
                }
            } else {
                let id = *id;
                state[id] = 2;
                order.push(id);
                stack.pop();
            }
        }
    }
    let mut formation = Formation {
        uses,
        values: vec![None; count],
        budget,
        caps: None,
        formation_work: 0,
        declared_work: 0,
        out: Prepared {
            named: Vec::new(),
            statics: Vec::new(),
            defaults: HashMap::new(),
            arena: ValueArena::default(),
            structs,
            arrays: Vec::new(),
            integers: HashMap::new(),
            annotations: HashMap::new(),
        },
    };
    let mut static_values = vec![None; p.statics.len()];
    for id in order {
        if id < count {
            let c = &p.constants[id];
            let ty = formation.annotation(&c.ty)?;
            formation.refresh(c.span)?;
            if let Some(reason) = formation
                .caps
                .as_ref()
                .unwrap()
                .materialization_error(ty, formation.types())
            {
                return Err(error(c.ty.span, reason));
            }
            let value = formation.evaluate(&c.value, Some(ty))?;
            constant_values::charge(
                &mut formation.declared_work,
                formation.out.arena.expanded(value),
                constant_values::MAX_VALUE_UNITS,
                c.span,
                "expanded declared constant values",
            )?;
            formation.values[id] = Some(value);
        } else if id >= static_base {
            let s = &p.statics[id - static_base];
            let ty = formation.annotation(&s.ty)?;
            formation.refresh(s.span)?;
            if let Some(reason) = formation
                .caps
                .as_ref()
                .unwrap()
                .materialization_error(ty, formation.types())
            {
                return Err(error(
                    s.ty.span,
                    format!("ineligible static type: {reason}"),
                ));
            }
            let value = formation.evaluate(&s.value, Some(ty))?;
            constant_values::charge(
                &mut formation.declared_work,
                formation.out.arena.expanded(value),
                constant_values::MAX_VALUE_UNITS,
                s.span,
                "expanded declared constant values",
            )?;
            static_values[id - static_base] = Some(value);
        } else if id >= default_base {
            let (s, f) = defaults[id - default_base];
            let field = &p.structs[s].fields[f];
            let ty = formation.annotation(&field.ty)?;
            formation.refresh(field.ty.span)?;
            if let Some(reason) = formation
                .caps
                .as_ref()
                .unwrap()
                .materialization_error(ty, formation.types())
            {
                return Err(error(
                    field.ty.span,
                    format!("ineligible field default: {reason}"),
                ));
            }
            let expression = field.default.as_ref().unwrap();
            let value = formation.evaluate(expression, Some(ty))?;
            constant_values::charge(
                &mut formation.declared_work,
                formation.out.arena.expanded(value),
                constant_values::MAX_VALUE_UNITS,
                expression.span,
                "expanded declared constant values",
            )?;
            formation.out.defaults.insert((s, f), value);
        } else {
            let index = id - count;
            let mut fields = Vec::new();
            for field in &p.structs[index].fields {
                if fields.iter().any(|(name, _)| name == &field.name.text) {
                    return Err(error(field.name.span, "duplicate field"));
                }
                let ty = formation.annotation(&field.ty)?;
                if ty.referent().is_some() {
                    return Err(error(field.ty.span, "reference fields are unsupported"));
                }
                fields.push((field.name.text.clone(), ty));
            }
            formation.out.structs[index].fields = fields;
            if let Some(variants) = &p.structs[index].variants {
                let mut resolved = Vec::new();
                for variant in variants {
                    let mut fields = Vec::new();
                    for field in &variant.fields {
                        if fields.iter().any(|(name, _)| name == &field.name.text) {
                            return Err(error(field.name.span, "duplicate named payload field"));
                        }
                        let ty = formation.annotation(&field.ty)?;
                        if ty.referent().is_some() {
                            return Err(error(field.ty.span, "reference payloads are unsupported"));
                        }
                        fields.push((field.name.text.clone(), ty));
                    }
                    resolved.push(crate::enums::VariantType {
                        name: variant.name.text.clone(),
                        kind: variant.kind,
                        fields,
                    });
                }
                formation.out.structs[index].variants = Some(resolved);
            }
            formation.caps = None;
        }
    }
    for a in &p.assertions {
        if formation.evaluate(a, Some(Type::Bool))? != ConstValue::Bool(true) {
            return Err(error(a.span, "compile-time assertion failed"));
        }
    }
    for e in &p.required_constants {
        formation.integer(e)?;
    }
    for e in &p.index_candidates {
        prepare_index(e, &mut formation)?;
    }
    for a in &p.type_annotations {
        formation.annotation(a)?;
    }
    ordinary_index_budgets(p, &formation.out.integers)?;
    formation.refresh(Span::new(0, 0))?;
    formation.out.named = p
        .constants
        .iter()
        .enumerate()
        .map(|(id, c)| {
            let value = formation.values[id].expect("evaluated declaration");
            NamedConstant {
                name: c.name.text.clone(),
                ty: value.ty(),
                value,
                declaration: c.span,
            }
        })
        .collect();
    formation.out.statics = p
        .statics
        .iter()
        .zip(static_values)
        .map(|(s, value)| {
            let value = value.expect("evaluated static");
            EvaluatedStatic {
                name: s.name.text.clone(),
                ty: value.ty(),
                value,
                declaration: s.span,
            }
        })
        .collect();
    Ok(formation.out)
}

// Classification is by resolved identities, never by catching evaluator failures.
fn classify_index(
    e: &Expr,
    uses: &HashMap<Span, Resolution>,
) -> Result<HashMap<Span, bool>, Diagnostic> {
    let mut modes = HashMap::new();
    let mut enclosed = std::collections::HashSet::new();
    let mut tree = vec![e];
    while let Some(part) = tree.pop() {
        if let ExprKind::Match(m) = &part.kind {
            for arm in &m.arms {
                for name in arm.pattern.names() {
                    enclosed.insert(name.span);
                }
            }
        }
        tree.extend(part.children());
    }
    let mut borrowed_roots = std::collections::HashSet::new();
    let mut pending = vec![(e, false)];
    while let Some((e, ready)) = pending.pop() {
        if modes.contains_key(&e.span) {
            continue;
        }
        if !ready {
            // A static used as an explicit borrow root is not a direct value read.
            // Only the root is exempt here; index operands retain ordinary resolution.
            if let ExprKind::Borrow { operand, .. } = &e.kind {
                let mut root = semantic::ungroup(operand);
                while let ExprKind::Field { owner, .. } = &root.kind {
                    root = semantic::ungroup(owner);
                }
                if let ExprKind::Name(n) = &root.kind {
                    borrowed_roots.insert(n.span);
                }
            }
            pending.push((e, true));
            pending.extend(e.children().into_iter().rev().map(|e| (e, false)));
            continue;
        }
        let own = match &e.kind {
            ExprKind::Name(n) => match uses.get(&n.span) {
                Some(Resolution::Local(_) | Resolution::Declaration(_)) => true,
                Some(Resolution::Pattern(declaration)) => !enclosed.contains(declaration),
                Some(Resolution::Static(_)) if borrowed_roots.contains(&n.span) => true,
                Some(Resolution::Constant(_)) => false,
                _ => {
                    constant_id(n, uses)?;
                    false
                }
            },
            ExprKind::Call { name, .. } => {
                if !matches!(uses.get(&name.span), Some(Resolution::Function(_))) {
                    return Err(error(name.span, "unresolved or non-function index call"));
                }
                true
            }
            ExprKind::Deref(_) | ExprKind::Borrow { .. } | ExprKind::Move(_) => true,
            _ => false,
        };
        modes.insert(e.span, own || e.children().iter().any(|e| modes[&e.span]));
    }
    Ok(modes)
}
fn prepare_index(e: &Expr, formation: &mut Formation<'_>) -> Result<(), Diagnostic> {
    let modes = classify_index(e, formation.uses)?;
    if !modes[&e.span] {
        formation.integer(e)?;
        return Ok(());
    }
    // Required subindices retain their larger budget; ordinary work in this
    // index has the existing 512-node limit, including nested runtime indices.
    let mut pending = vec![e];
    let mut nodes = 0usize;
    while let Some(part) = pending.pop() {
        nodes += 1;
        if nodes > 512 {
            return Err(error(
                e.span,
                "ordinary runtime index expression node limit exceeded (512)",
            ));
        }
        if let ExprKind::Field { owner, field } = &part.kind
            && let ProjectionKind::Index(index) = &field.kind
        {
            pending.push(owner);
            if modes[&index.span] {
                pending.push(index);
            } else {
                formation.integer(index)?;
            }
        } else if let ExprKind::Repeat { value, count } = &part.kind {
            formation.integer(count)?;
            pending.push(value);
        } else {
            pending.extend(part.children());
        }
    }
    Ok(())
}

fn ordinary_index_budgets(p: &Program, integers: &HashMap<Span, usize>) -> Result<(), Diagnostic> {
    let mut statements: Vec<_> = p.functions.iter().flat_map(|f| f.body.iter()).collect();
    while let Some(s) = statements.pop() {
        let mut expressions = Vec::new();
        match &s.kind {
            StatementKind::Match(m) => {
                expressions.push(&m.scrutinee);
                for arm in &m.arms {
                    if let crate::ast::MatchBody::Block(b) = &arm.body {
                        statements.extend(&b.statements);
                    }
                }
            }
            StatementKind::Binding { value, .. } | StatementKind::Return(value) => {
                expressions.extend(value)
            }
            StatementKind::Assign { value, .. } => expressions.push(value),
            StatementKind::Write { target, value } => {
                expressions.push(target);
                expressions.push(value);
            }
            StatementKind::Call(e) | StatementKind::Drop(e) => expressions.push(e),
            StatementKind::Block(b) | StatementKind::Loop(b) => statements.extend(&b.statements),
            StatementKind::While { condition, body } => {
                expressions.push(condition);
                statements.extend(&body.statements);
            }
            StatementKind::If {
                condition,
                then_block,
                otherwise,
            } => {
                expressions.push(condition);
                statements.extend(&then_block.statements);
                if let Some(s) = otherwise {
                    statements.push(s);
                }
            }
            _ => {}
        }
        for e in expressions {
            let mut pending = vec![e];
            let mut nodes = 0usize;
            while let Some(part) = pending.pop() {
                nodes += 1;
                if nodes > 512 {
                    return Err(error(
                        e.span,
                        "ordinary expression node resource limit exceeded (512)",
                    ));
                }
                match &part.kind {
                    ExprKind::Field { owner, field } => {
                        pending.push(owner);
                        if let ProjectionKind::Index(index) = &field.kind
                            && !integers.contains_key(&index.span)
                        {
                            pending.push(index);
                        }
                    }
                    ExprKind::Repeat { value, .. } => pending.push(value),
                    _ => pending.extend(part.children()),
                }
            }
        }
    }
    Ok(())
}
