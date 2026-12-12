//! Bounded sum-type model. No raw-memory validity or runtime lifecycle proof.
use super::*;
use crate::inspection::Arguments;
use crate::representation::{
    arithmetic::checked_align_up,
    layout::finalize_layout,
    storage::checked_storage_range,
    validity::{self, RawRepresentation, Validity},
};
use crate::{Context, DeclId, Primitive};
use std::collections::BTreeSet;
fn error(code: &'static str, detail: impl Into<String>) -> AggregateError {
    Cause::Sum {
        code,
        detail: detail.into(),
    }
    .into()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SumPolicy {
    Explicit,
    NicheAware,
}
#[derive(Clone, Copy, Debug)]
pub struct SumLimits {
    pub variants: usize,
    pub intervals: usize,
    pub interpretation_work: usize,
    pub interpretation_depth: usize,
}
impl Default for SumLimits {
    fn default() -> Self {
        Self {
            variants: 1024,
            intervals: 1024,
            interpretation_work: 100_000,
            interpretation_depth: 64,
        }
    }
}
impl SumLimits {
    fn validate(self) -> Result<Self> {
        if self.variants == 0
            || self.variants > 1024
            || self.intervals == 0
            || self.intervals > 1024
            || self.interpretation_work == 0
            || self.interpretation_work > 1_000_000
            || self.interpretation_depth == 0
            || self.interpretation_depth > 64
        {
            Err(error("LAB007-E034", "invalid sum limits"))
        } else {
            Ok(self)
        }
    }
}
#[derive(Clone, Debug)]
pub enum VariantPayload {
    Empty,
    Positional(Vec<FieldTypeExpr>),
    Named(Vec<FieldDefinition>),
}
impl VariantPayload {
    fn fields(&self) -> Vec<(Option<&str>, &FieldTypeExpr)> {
        match self {
            Self::Empty => vec![],
            Self::Positional(v) => v.iter().map(|t| (None, t)).collect(),
            Self::Named(v) => v.iter().map(|f| (Some(f.name.as_str()), &f.ty)).collect(),
        }
    }
    fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::Positional(v) => v.len(),
            Self::Named(v) => v.len(),
        }
    }
}
#[derive(Clone, Debug)]
pub struct VariantDefinition {
    pub name: String,
    pub payload: VariantPayload,
}
#[derive(Clone, Debug)]
pub struct EnumDefinition {
    pub declaration: DeclId,
    pub variants: Vec<VariantDefinition>,
}
impl StructRegistry<'_> {
    pub fn enum_definition(&self, id: &DeclId) -> Option<&EnumDefinition> {
        self.enums.get(id)
    }
    pub fn insert_enum(&mut self, definition: EnumDefinition) -> Result<()> {
        let id = &definition.declaration;
        if self.definition(id).is_some() || self.enums.contains_key(id) {
            return Err(Cause::ConflictingDefinition(id.clone()).into());
        }
        let params = definitions::parameters(self.semantic, id)?;
        if definition.variants.len() > 1024 {
            return Err(error("LAB007-E036", "variant count exceeds 1024"));
        }
        let mut budget = Budget::new(AnalysisLimits::default())?;
        let mut names = BTreeSet::new();
        for (i, v) in definition.variants.iter().enumerate() {
            budget.work()?;
            if !names.insert(&v.name) {
                return Err(error(
                    "LAB007-E035",
                    format!("duplicate variant {}", v.name),
                ));
            }
            budget.fields(v.payload.len())?;
            let mut fields = BTreeSet::new();
            for (j, (name, expr)) in v.payload.fields().iter().enumerate() {
                if let Some(name) = name {
                    if !fields.insert(*name) {
                        return Err(error("LAB007-E034", "duplicate payload field"));
                    }
                }
                definitions::validate_expr(expr, params, self.semantic, &mut budget, 0).map_err(
                    |e| {
                        e.at(
                            Dependency::Field {
                                index: j,
                                name: name.unwrap_or("").into(),
                            },
                            64,
                        )
                        .at(
                            Dependency::Variant {
                                index: i,
                                name: v.name.clone(),
                            },
                            64,
                        )
                    },
                )?;
            }
        }
        self.enums
            .insert(definition.declaration.clone(), definition);
        Ok(())
    }
}
impl Resolver<'_, '_> {
    pub fn with_sum_policy(mut self, policy: SumPolicy) -> Self {
        self.sum_policy = policy;
        self
    }
    pub fn with_sum_limits(mut self, limits: SumLimits) -> Result<Self> {
        self.sum_limits = limits.validate()?;
        Ok(self)
    }
}
/// Numerical capacity helper, domain 0..=u64::MAX; no variant allocation.
pub fn select_tag(count: u64) -> Option<Primitive> {
    match count {
        0 | 1 => None,
        2..=256 => Some(Primitive::U8),
        257..=65536 => Some(Primitive::U16),
        65537..=4294967296 => Some(Primitive::U32),
        _ => Some(Primitive::U64),
    }
}
fn tag_width(tag: Primitive) -> u8 {
    match tag {
        Primitive::U8 => 8,
        Primitive::U16 => 16,
        Primitive::U32 => 32,
        Primitive::U64 => 64,
        _ => unreachable!("selected unsigned tag"),
    }
}
/// Dense numerical interpretation independent of integrated variant limits.
pub fn decode_dense_tag(count: u64, raw: u64) -> Result<u64> {
    let tag = select_tag(count).ok_or_else(|| error("LAB007-E037", "no explicit tag"))?;
    let width = tag_width(tag);
    if width < 64 && raw >> width != 0 {
        return Err(error("LAB007-E037", "tag width exceeded"));
    }
    if raw >= count {
        return Err(error("LAB007-E037", "unassigned tag"));
    }
    Ok(raw)
}
#[derive(Clone, Debug)]
pub struct ExplicitLayout {
    pub tag: Primitive,
    pub tag_layout: ValidatedLayout,
    pub payload_offset: u64,
    pub payload_layout: ValidatedLayout,
    pub layout: ValidatedLayout,
}
pub fn explicit_layout(payloads: &[ValidatedLayout], target: &Target) -> Result<ExplicitLayout> {
    if payloads.len() > 1024 {
        return Err(error("LAB007-E036", "too many payloads"));
    }
    let tag = select_tag(payloads.len() as u64).ok_or_else(|| {
        error(
            "LAB007-E037",
            "explicit layout requires at least two alternatives",
        )
    })?;
    let canonical = Context::default().canonicalize(&Type::Primitive(tag))?;
    let tag_layout = ValidatedLayout::try_from(layout::layout(&canonical, target)?)?;
    let mut size = 0;
    let mut alignment = 1;
    for p in payloads {
        p.check_target(target.layout_limits())?;
        size = size.max(p.size());
        alignment = alignment.max(p.alignment());
    }
    let payload_layout = finalize_layout(size, alignment, target.layout_limits())?.layout();
    let payload_offset = checked_align_up(tag_layout.size(), alignment)?;
    let total = add(payload_offset, payload_layout.size(), "sum payload extent")?;
    let layout = finalize_layout(
        total,
        alignment.max(tag_layout.alignment()),
        target.layout_limits(),
    )?
    .layout();
    Ok(ExplicitLayout {
        tag,
        tag_layout,
        payload_offset,
        payload_layout,
        layout,
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScalarRange {
    pub first: u64,
    pub last: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScalarNiches {
    width: u8,
    available: Vec<ScalarRange>,
}
impl ScalarNiches {
    pub fn width(&self) -> u8 {
        self.width
    }
    pub fn ranges(&self) -> &[ScalarRange] {
        &self.available
    }
    pub fn capacity(&self) -> u128 {
        self.available
            .iter()
            .map(|r| u128::from(r.last) - u128::from(r.first) + 1)
            .sum()
    }
    pub fn contains(&self, bits: u64) -> bool {
        self.available
            .iter()
            .any(|r| r.first <= bits && bits <= r.last)
    }
    /// Immutable bounded numerical allocation; no constructor accepts trusted ranges.
    pub fn allocate(&self, count: usize) -> Result<Option<(Vec<u64>, Self)>> {
        if count > 100_000 {
            return Err(error("LAB007-E042", "numerical allocation limit 100000"));
        }
        if count as u128 > self.capacity() {
            return Ok(None);
        }
        let mut remaining = self.clone();
        let mut values = Vec::new();
        for _ in 0..count {
            let r = &mut remaining.available[0];
            let value = r.first;
            values.push(value);
            if r.first == r.last {
                remaining.available.remove(0);
            } else {
                r.first += 1;
            }
        }
        Ok(Some((values, remaining)))
    }
}
pub fn scalar_niches(ty: &CanonicalType, target: &Target) -> Result<Option<ScalarNiches>> {
    if !matches!(ty.primitive(), Some(Primitive::Bool | Primitive::Char)) {
        return Ok(None);
    }
    let (width, min, max, excluded) = match validity::validity(ty, target)? {
        Validity::InclusiveRange { width, min, max } => (width, min, max, vec![]),
        Validity::RangeWithExclusions {
            width,
            min,
            max,
            excluded,
        } => (width, min, max, excluded.to_vec()),
        _ => {
            return Err(error(
                "LAB007-E041",
                "unexpected established scalar descriptor",
            ))
        }
    };
    let last = if width == 64 {
        u64::MAX
    } else {
        (1u64 << width) - 1
    };
    let mut ranges = Vec::new();
    if min > 0 {
        ranges.push(ScalarRange {
            first: 0,
            last: min - 1,
        });
    }
    for (first, last) in excluded {
        ranges.push(ScalarRange { first, last });
    }
    if max < last {
        ranges.push(ScalarRange {
            first: max + 1,
            last,
        });
    }
    let mut end = None;
    for r in &ranges {
        if r.first > r.last || r.last > last || end.is_some_and(|e| r.first <= e) {
            return Err(error("LAB007-E041", "invalid established interval"));
        }
        end = Some(r.last);
    }
    Ok(Some(ScalarNiches {
        width,
        available: ranges,
    }))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InhabitednessEvidence {
    ProvenInhabited,
    ProvenUninhabited,
    Unknown,
}
#[derive(Debug)]
pub struct PayloadRepresentation {
    placement: AggregateLayout,
    fields: Vec<FieldMetadata>,
}
impl PayloadRepresentation {
    pub fn layout(&self) -> ValidatedLayout {
        self.placement.layout()
    }
    pub fn placement(&self) -> &AggregateLayout {
        &self.placement
    }
}
#[derive(Debug)]
pub struct VariantRepresentation {
    name: String,
    evidence: InhabitednessEvidence,
    payload: Option<PayloadRepresentation>,
}
impl VariantRepresentation {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn inhabitedness(&self) -> InhabitednessEvidence {
        self.evidence
    }
    pub fn payload(&self) -> Option<&PayloadRepresentation> {
        self.payload.as_ref()
    }
}
#[derive(Debug)]
pub enum SumEncoding {
    Explicit {
        physical: ExplicitLayout,
        mapping: Vec<usize>,
        fallback: bool,
    },
    Single {
        variant: usize,
    },
    Niche {
        carrier_variant: usize,
        carrier_node: usize,
        assigned: Vec<(u64, usize)>,
        remaining: niche::NicheEvidence,
    },
}
#[derive(Debug)]
pub struct SumRepresentation {
    layout: ValidatedLayout,
    variants: Vec<VariantRepresentation>,
    encoding: SumEncoding,
}
impl SumRepresentation {
    pub fn layout(&self) -> ValidatedLayout {
        self.layout
    }
    pub fn variants(&self) -> &[VariantRepresentation] {
        &self.variants
    }
    pub fn encoding(&self) -> &SumEncoding {
        &self.encoding
    }
    pub fn encode_variant(&self, variant: usize) -> Result<u64> {
        let v = self
            .variants
            .get(variant)
            .ok_or_else(|| error("LAB007-E038", "unknown variant"))?;
        if v.payload.is_none() {
            return Err(error("LAB007-E039", "omitted variant"));
        }
        match &self.encoding {
            SumEncoding::Explicit { mapping, .. } => Ok(mapping
                .iter()
                .position(|&v| v == variant)
                .expect("represented mapping")
                as u64),
            _ => Err(error("LAB007-E037", "no explicit tag")),
        }
    }
    pub fn decode_tag(&self, raw: u64) -> Result<usize> {
        match &self.encoding {
            SumEncoding::Explicit { mapping, .. } => {
                Ok(mapping[decode_dense_tag(mapping.len() as u64, raw)? as usize])
            }
            _ => Err(error("LAB007-E037", "no explicit tag")),
        }
    }
    pub fn variant(&self, index: usize) -> Result<&VariantRepresentation> {
        self.variants
            .get(index)
            .ok_or_else(|| error("LAB007-E038", "unknown variant"))
    }
    fn payload_offset(&self) -> u64 {
        match &self.encoding {
            SumEncoding::Explicit { physical, .. } => physical.payload_offset,
            _ => 0,
        }
    }
}
#[path = "sum_niche.rs"]
mod niche;
pub use niche::NicheEvidence;
impl State<'_, '_, '_> {
    pub(super) fn build_sum(
        &mut self,
        definition: &EnumDefinition,
        args: Arguments<'_>,
        depth: usize,
    ) -> Result<SumRepresentation> {
        if definition.variants.len() > self.resolver.sum_limits.variants {
            return Err(error("LAB007-E036", "variant count limit"));
        }
        let mut variants = Vec::new();
        let path = self.budget.limits.diagnostic_path;
        for (index, v) in definition.variants.iter().enumerate() {
            let payload = (|| -> Result<VariantRepresentation> {
                self.budget.work()?;
                self.budget.fields(v.payload.len())?;
                let mut canonical = Vec::new();
                for (j, (name, expr)) in v.payload.fields().into_iter().enumerate() {
                    let c = (|| {
                        self.budget.work()?;
                        let t = substitution::substitute(expr, args, &mut self.budget, 0)?;
                        self.establish(&t)
                    })()
                    .map_err(|e| {
                        e.at(
                            Dependency::Field {
                                index: j,
                                name: name.unwrap_or("").into(),
                            },
                            path,
                        )
                    })?;
                    canonical.push((name.map(str::to_owned), c));
                }
                if canonical
                    .iter()
                    .any(|(_, c)| c.primitive() == Some(Primitive::Never))
                {
                    return Ok(VariantRepresentation {
                        name: v.name.clone(),
                        evidence: InhabitednessEvidence::ProvenUninhabited,
                        payload: None,
                    });
                }
                let evidence = if canonical.iter().all(|(_, c)| c.primitive().is_some()) {
                    InhabitednessEvidence::ProvenInhabited
                } else {
                    InhabitednessEvidence::Unknown
                };
                let mut fields = Vec::new();
                for (j, (name, c)) in canonical.into_iter().enumerate() {
                    let child = self.resolve(c, depth + 1).map_err(|e| {
                        e.at(
                            Dependency::Field {
                                index: j,
                                name: name.clone().unwrap_or_default(),
                            },
                            path,
                        )
                    })?;
                    fields.push(FieldMetadata { name, child });
                }
                let placement = self.place(&fields)?;
                Ok(VariantRepresentation {
                    name: v.name.clone(),
                    evidence,
                    payload: Some(PayloadRepresentation { placement, fields }),
                })
            })()
            .map_err(|e| {
                e.at(
                    Dependency::Variant {
                        index,
                        name: v.name.clone(),
                    },
                    path,
                )
            })?;
            variants.push(payload);
        }
        let represented: Vec<_> = variants
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.payload.as_ref().map(|_| i))
            .collect();
        for _ in &represented {
            self.budget.work()?;
        }
        if represented.is_empty() {
            return Err(error(
                "LAB007-E040",
                "proven uninhabited; ordinary layout deferred",
            ));
        }
        if represented.len() == 1 {
            let variant = represented[0];
            return Ok(SumRepresentation {
                layout: variants[variant].payload.as_ref().unwrap().layout(),
                variants,
                encoding: SumEncoding::Single { variant },
            });
        }
        if self.resolver.sum_policy == SumPolicy::NicheAware {
            let mut carrier = None;
            let mut eligible = true;
            for &i in &represented {
                self.budget.work()?;
                let p = variants[i].payload.as_ref().unwrap();
                if p.fields.is_empty() {
                    continue;
                }
                if p.fields.len() == 1 {
                    let child = p.fields[0].child;
                    if self.nodes[child].identity().primitive() == Some(Primitive::Unit) {
                        continue;
                    }
                    if carrier.is_none() {
                        if let Some(niches) = self.niche_for(child)? {
                            carrier = Some((i, child, niches));
                            continue;
                        }
                    }
                }
                eligible = false;
            }
            if eligible {
                if let Some((carrier_variant, carrier_node, niches)) = carrier {
                    let others: Vec<_> = represented
                        .iter()
                        .copied()
                        .filter(|&i| i != carrier_variant)
                        .collect();
                    for _ in &others {
                        self.budget.work()?;
                    }
                    if let Some(encoding) =
                        niches.select(self, carrier_variant, carrier_node, others)?
                    {
                        return Ok(SumRepresentation {
                            layout: self.nodes[carrier_node].layout(),
                            variants,
                            encoding,
                        });
                    }
                }
            }
        }
        let payloads: Vec<_> = represented
            .iter()
            .map(|&i| variants[i].payload.as_ref().unwrap().layout())
            .collect();
        let payload_free_only = represented.iter().all(|&i| {
            let p = variants[i].payload.as_ref().unwrap();
            p.fields.is_empty()
                || (p.fields.len() == 1
                    && self.nodes[p.fields[0].child].identity().primitive()
                        == Some(Primitive::Unit))
        });
        let physical = explicit_layout(&payloads, self.resolver.target)?;
        let layout = physical.layout;
        Ok(SumRepresentation {
            layout,
            variants,
            encoding: SumEncoding::Explicit {
                physical,
                mapping: represented,
                fallback: self.resolver.sum_policy == SumPolicy::NicheAware && !payload_free_only,
            },
        })
    }
}
#[derive(Clone, Debug, Default)]
pub struct EncodingInput {
    pub tag: Option<u64>,
    pub scalar: Option<u64>,
    pub payload: Option<Box<EncodingInput>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterpretationEvidence {
    ValidScalarEncoding,
    NoPayloadRequired,
    AdditionalValidationRequired,
}
#[derive(Debug, PartialEq, Eq)]
pub struct InterpretationResult {
    pub variants: Vec<usize>,
    pub evidence: InterpretationEvidence,
}
impl Analysis {
    pub fn interpret(&self, input: &EncodingInput) -> Result<InterpretationResult> {
        let mut work = 0;
        self.interpret_node(self.root, input, 0, &mut work)
    }
    fn interpret_node(
        &self,
        node: usize,
        input: &EncodingInput,
        depth: usize,
        work: &mut usize,
    ) -> Result<InterpretationResult> {
        *work += 1;
        if depth > self.sum_limits.interpretation_depth
            || *work > self.sum_limits.interpretation_work
        {
            return Err(error("LAB007-E045", "interpretation budget"));
        }
        let r = &self.nodes[node];
        match r.representation() {
            Representation::Pointer { kind, .. } => {
                let bits = input
                    .scalar
                    .ok_or(crate::representation::pointer::PointerError::Encoding)?;
                crate::representation::pointer::interpret_pointer(&self.target, *kind, bits)?;
                Ok(InterpretationResult {
                    variants: vec![],
                    evidence: InterpretationEvidence::AdditionalValidationRequired,
                })
            }
            Representation::Primitive(_) => {
                if r.identity().primitive() == Some(Primitive::Unit) {
                    return Ok(InterpretationResult {
                        variants: vec![],
                        evidence: InterpretationEvidence::NoPayloadRequired,
                    });
                }
                let bits = input
                    .scalar
                    .ok_or_else(|| error("LAB007-E043", "missing scalar payload"))?;
                validity::validate(r.identity(), &self.target, RawRepresentation::Bits(bits))
                    .map_err(|e| AggregateError::from(Cause::InvalidSumScalar(e)))?;
                Ok(InterpretationResult {
                    variants: vec![],
                    evidence: InterpretationEvidence::ValidScalarEncoding,
                })
            }
            Representation::Sum(s) => {
                let (variant, child_input) = match &s.encoding {
                    SumEncoding::Explicit { .. } => (
                        s.decode_tag(
                            input
                                .tag
                                .ok_or_else(|| error("LAB007-E037", "missing tag"))?,
                        )?,
                        input.payload.as_deref().unwrap_or(input),
                    ),
                    SumEncoding::Single { variant } => (*variant, input),
                    SumEncoding::Niche {
                        carrier_variant,
                        carrier_node,
                        assigned,
                        remaining,
                    } => {
                        let bits = input
                            .scalar
                            .ok_or_else(|| error("LAB007-E037", "missing niche encoding"))?;
                        match remaining {
                            NicheEvidence::Scalar(n) => {
                                if n.width < 64 && bits >> n.width != 0 {
                                    return Err(error("LAB007-E037", "scalar width exceeded"));
                                }
                            }
                            NicheEvidence::PointerNull { evidence, .. } => {
                                *work += 1;
                                if *work > self.sum_limits.interpretation_work {
                                    return Err(error("LAB007-E045", "pointer evidence budget"));
                                }
                                if evidence.target() != &self.target.complete_configuration() {
                                    return Err(
                                        crate::representation::pointer::PointerError::NicheEvidence
                                            .into(),
                                    );
                                }
                                crate::representation::pointer::check_address(
                                    bits.into(),
                                    self.target.pointer_configuration().address_bits,
                                )?;
                            }
                        }
                        for &(value, variant) in assigned {
                            *work += 1;
                            if *work > self.sum_limits.interpretation_work {
                                return Err(error("LAB007-E045", "mapping scan budget"));
                            }
                            if value == bits {
                                return Ok(InterpretationResult {
                                    variants: vec![variant],
                                    evidence: InterpretationEvidence::NoPayloadRequired,
                                });
                            }
                        }
                        if remaining.contains(bits) {
                            return Err(error("LAB007-E037", "unassigned niche encoding"));
                        }
                        let mut result = self
                            .interpret_node(*carrier_node, input, depth + 1, work)
                            .map_err(|e| {
                                e.at(
                                    Dependency::Variant {
                                        index: *carrier_variant,
                                        name: s.variants[*carrier_variant].name.clone(),
                                    },
                                    self.limits.diagnostic_path,
                                )
                            })?;
                        result.variants.insert(0, *carrier_variant);
                        return Ok(result);
                    }
                };
                let p = s.variants[variant].payload.as_ref().unwrap();
                let mut result = if p.fields.is_empty() {
                    InterpretationResult {
                        variants: vec![],
                        evidence: InterpretationEvidence::NoPayloadRequired,
                    }
                } else if p.fields.len() == 1 {
                    self.interpret_node(p.fields[0].child, child_input, depth + 1, work)
                        .map_err(|e| {
                            e.at(
                                Dependency::Variant {
                                    index: variant,
                                    name: s.variants[variant].name.clone(),
                                },
                                self.limits.diagnostic_path,
                            )
                        })?
                } else {
                    InterpretationResult {
                        variants: vec![],
                        evidence: InterpretationEvidence::AdditionalValidationRequired,
                    }
                };
                result.variants.insert(0, variant);
                Ok(result)
            }
            _ => Ok(InterpretationResult {
                variants: vec![],
                evidence: InterpretationEvidence::AdditionalValidationRequired,
            }),
        }
    }
}
#[derive(Clone, Debug)]
pub enum SumQueryStep {
    Variant(String),
    VariantPosition(usize),
    Field(String),
    Position(usize),
    Element(u64),
}
#[derive(Debug)]
pub struct SumQueryResult<'a> {
    pub node: Option<&'a RepresentationNode>,
    pub variant: Option<&'a VariantRepresentation>,
    pub layout: ValidatedLayout,
    pub offset: u64,
}
impl Analysis {
    /// Conditional metadata only; selection is not evidence of a runtime discriminant.
    pub fn sum_query(&self, path: &[SumQueryStep]) -> Result<SumQueryResult<'_>> {
        if path.len() > self.limits.depth {
            return Err(error("LAB007-E044", "query depth"));
        }
        let mut node = self.root;
        let mut payload: Option<&PayloadRepresentation> = None;
        let mut variant = None;
        let mut offset = 0;
        let mut work = 0;
        for (step_index, step) in path.iter().enumerate() {
            work += 1;
            if work > self.limits.work {
                return Err(Cause::Work(self.limits.work).into());
            }
            let parent = payload.map_or_else(|| self.nodes[node].layout(), |p| p.layout());
            let result = (|| -> Result<()> {
                if matches!(
                    step,
                    SumQueryStep::Variant(_) | SumQueryStep::VariantPosition(_)
                ) {
                    if payload.is_some() {
                        return Err(error(
                            "LAB007-E044",
                            "select payload field before nested variant",
                        ));
                    }
                    let Representation::Sum(s) = self.nodes[node].representation() else {
                        return Err(error("LAB007-E044", "not a sum"));
                    };
                    let i = match step {
                        SumQueryStep::Variant(name) => {
                            let mut found = None;
                            for (i, v) in s.variants.iter().enumerate() {
                                work += 1;
                                if work > self.limits.work {
                                    return Err(Cause::Work(self.limits.work).into());
                                }
                                if &v.name == name {
                                    found = Some(i);
                                    break;
                                }
                            }
                            found.ok_or_else(|| error("LAB007-E038", "unknown variant name"))?
                        }
                        SumQueryStep::VariantPosition(i) => *i,
                        _ => unreachable!(),
                    };
                    let v = s.variant(i)?;
                    let p = v
                        .payload
                        .as_ref()
                        .ok_or_else(|| error("LAB007-E039", "omitted variant"))?;
                    checked_storage_range(parent.size(), s.payload_offset(), p.layout().size())?;
                    offset = add(offset, s.payload_offset(), "variant offset")?;
                    payload = Some(p);
                    variant = Some(v);
                } else {
                    let (fields, placement) = if let Some(p) = payload {
                        (Some(p.fields.as_slice()), Some(&p.placement))
                    } else {
                        match self.nodes[node].representation() {
                            Representation::Struct { fields, placement }
                            | Representation::Tuple { fields, placement } => {
                                (Some(fields.as_slice()), Some(placement))
                            }
                            _ => (None, None),
                        }
                    };
                    let (child, local) = match step {
                        SumQueryStep::Field(name) => {
                            let fields = fields.ok_or_else(|| {
                                error(
                                    "LAB007-E044",
                                    "field requires selected payload or aggregate",
                                )
                            })?;
                            let mut found = None;
                            for (i, f) in fields.iter().enumerate() {
                                work += 1;
                                if work > self.limits.work {
                                    return Err(Cause::Work(self.limits.work).into());
                                }
                                if f.name() == Some(name.as_str()) {
                                    found = Some(i);
                                    break;
                                }
                            }
                            let i = found.ok_or_else(|| error("LAB007-E032", "unknown field"))?;
                            (fields[i].child, placement.unwrap().field(i)?.offset())
                        }
                        SumQueryStep::Position(i) => {
                            let fields = fields.ok_or_else(|| {
                                error("LAB007-E044", "position requires selected payload")
                            })?;
                            let f = fields.get(*i).ok_or_else(|| {
                                error("LAB007-E044", "field position out of bounds")
                            })?;
                            (f.child, placement.unwrap().field(*i)?.offset())
                        }
                        SumQueryStep::Element(i) => {
                            if payload.is_some() {
                                return Err(error(
                                    "LAB007-E044",
                                    "select array payload field first",
                                ));
                            }
                            let Representation::Array { storage, element } =
                                self.nodes[node].representation()
                            else {
                                return Err(error("LAB007-E044", "not array"));
                            };
                            (*element, storage.element_offset(*i)?)
                        }
                        _ => unreachable!(),
                    };
                    checked_storage_range(parent.size(), local, self.nodes[child].layout().size())?;
                    offset = add(offset, local, "sum query offset")?;
                    node = child;
                    payload = None;
                    variant = None;
                }
                let size =
                    payload.map_or_else(|| self.nodes[node].layout().size(), |p| p.layout().size());
                checked_storage_range(self.root().layout().size(), offset, size)?;
                Ok(())
            })();
            result.map_err(|e| e.at(Dependency::Query(step_index), self.limits.diagnostic_path))?;
        }
        Ok(SumQueryResult {
            node: if payload.is_none() {
                Some(&self.nodes[node])
            } else {
                None
            },
            variant,
            layout: payload.map_or_else(|| self.nodes[node].layout(), |p| p.layout()),
            offset,
        })
    }
}
