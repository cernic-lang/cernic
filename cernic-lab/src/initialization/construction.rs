use super::*;
use crate::representation::{
    aggregate::InhabitednessEvidence,
    validity::{self, RawRepresentation},
};

/// Trusted construction asserts semantic validity, ownership and dependencies
/// not verified by this model. Primitive evidence verifies representation only.
#[derive(Clone, Debug)]
pub enum Evidence {
    Primitive(RawRepresentation),
    Trusted(&'static str),
}
impl Data {
    pub(super) fn fresh(&mut self) -> Result<u64> {
        self.serial = self
            .serial
            .checked_add(1)
            .ok_or_else(|| err(Category::IdentityExhausted, "occupation identity"))?;
        Ok(self.serial)
    }
    pub(super) fn touch(&mut self, i: usize) -> Result<()> {
        self.places[i].revision = self.places[i]
            .revision
            .checked_add(1)
            .ok_or_else(|| err(Category::IdentityExhausted, "revision"))?;
        Ok(())
    }
}
impl StorageModel<'_, '_> {
    pub(super) fn event(&self, d: &mut Data, i: usize, kind: EventKind, identity: Option<u64>) {
        d.events.push(Event {
            kind,
            place: self.id(i),
            identity,
        });
    }
    pub(super) fn count(&self, p: &Place, variant: Option<usize>) -> Result<usize> {
        let q = p.analysis.sum_query(&p.path)?;
        let node = q.node.ok_or_else(|| err(Category::Inconsistent, "node"))?;
        match node.representation() {
            Representation::Struct { fields, .. } | Representation::Tuple { fields, .. } => {
                if variant.is_some() {
                    return Err(err(Category::Variant, "not a sum"));
                }
                Ok(fields.len())
            }
            Representation::Array { storage, .. } => {
                if variant.is_some() {
                    return Err(err(Category::Variant, "not a sum"));
                }
                if storage.count() > self.limits.array_elements as u64 {
                    return Err(err(Category::Resource, "fixed-array component limit"));
                }
                Ok(storage.count() as usize)
            }
            Representation::Sum(s) => {
                let v = variant
                    .and_then(|i| s.variants().get(i))
                    .ok_or_else(|| err(Category::Variant, "select semantic variant"))?;
                if v.inhabitedness() == InhabitednessEvidence::ProvenUninhabited {
                    return Err(err(Category::Uninhabited, "omitted alternative"));
                }
                let p = v
                    .payload()
                    .ok_or_else(|| err(Category::Uninhabited, "no constructible payload"))?;
                Ok(p.placement().fields().len())
            }
            _ => Err(err(
                Category::Construction,
                "indivisible value uses initialize",
            )),
        }
    }
    pub(super) fn key(p: &Place, index: usize) -> usize {
        p.selected.map_or(index, |v| (v + 1) * 1024 + index)
    }
    pub fn component(&mut self, parent: &PlaceId, index: usize) -> Result<PlaceId> {
        self.edit(|s, d, w| {
            let i = s.index(d, parent)?;
            w.charge(d.places[i].path.len() + 1)?;
            let p = &d.places[i];
            let n = s.count(p, p.selected)?;
            if index >= n {
                return Err(err(Category::Component, "semantic component index"));
            }
            let key = Self::key(p, index);
            if let Some(&child) = p.children.get(&key) {
                return Ok(s.id(child));
            }
            if !matches!(p.state, State::Constructing(_)) {
                return Err(err(
                    Category::Construction,
                    "materialize during construction",
                ));
            }
            let mut path = p.path.clone();
            if let Some(v) = p.selected {
                path.push(SumQueryStep::VariantPosition(v));
            }
            let node = p.analysis.sum_query(&p.path)?.node.unwrap();
            path.push(
                if matches!(node.representation(), Representation::Array { .. }) {
                    SumQueryStep::Element(index as u64)
                } else {
                    SumQueryStep::Position(index)
                },
            );
            if path.len() > s.limits.depth {
                return Err(err(Category::Resource, "semantic path depth"));
            }
            let q = p.analysis.sum_query(&path)?;
            let base = p.pointer.address() - p.analysis.sum_query(&p.path)?.offset;
            let address = base
                .checked_add(q.offset)
                .ok_or_else(|| err(Category::InvalidPlace, "projection overflow"))?;
            let pointer = s.universe.derive_with_address(&p.pointer, address)?;
            s.check_numerical(&pointer, q.layout)?;
            let child = Place {
                analysis: p.analysis.clone(),
                path,
                pointer,
                parent: Some(i),
                children: BTreeMap::new(),
                state: State::Vacant,
                revision: 0,
                selected: None,
                journal: vec![],
                lifecycle: Lifecycle::default(),
                obligation: None,
                raw: None,
                reservation: None,
                sequence: None,
            };
            let ci = d.places.len();
            d.places.push(child);
            d.places[i].children.insert(key, ci);
            Ok(s.id(ci))
        })
    }
    pub(super) fn construction_index(&self, d: &Data, c: &ConstructionId) -> Result<usize> {
        let i = self.index(d, &c.place)?;
        if !matches!(d.places[i].state,State::Constructing(x) if x==c.serial) {
            return Err(err(Category::ExpiredConstruction, "current construction"));
        }
        Ok(i)
    }
    pub(super) fn may_start(&self, d: &Data, i: usize) -> Result<()> {
        let p = &d.places[i];
        if p.sequence.is_some() {
            return Err(err(Category::Boundary, "use prefix transition"));
        }
        if !matches!(p.state, State::Vacant) {
            return Err(err(
                if p.parent.is_some() {
                    Category::DuplicateComponent
                } else {
                    Category::NotVacant
                },
                "already occupied",
            ));
        }
        if let Some(pi) = p.parent {
            let parent = &d.places[pi];
            if !matches!(parent.state, State::Constructing(_)) {
                return Err(err(Category::Construction, "parent not constructing"));
            }
            if parent
                .journal
                .iter()
                .any(|&j| matches!(d.places[j].state, State::Constructing(_)))
            {
                return Err(err(
                    Category::Construction,
                    "finish nested child before next initializer",
                ));
            }
        }
        Ok(())
    }
    pub(super) fn record_child(&self, d: &mut Data, i: usize) -> Result<()> {
        if let Some(parent) = d.places[i].parent {
            if !d.places[parent].journal.contains(&i) {
                d.places[parent].journal.push(i);
            }
            d.touch(parent)?;
        }
        Ok(())
    }
    pub fn begin(
        &mut self,
        place: &PlaceId,
        a: &Assumption,
        variant: Option<usize>,
        lifecycle: Lifecycle,
    ) -> Result<ConstructionId> {
        self.edit(|s, d, w| {
            let i = s.authorize(d, place, a, Operation::Begin)?;
            s.may_start(d, i)?;
            w.charge(s.count(&d.places[i], variant)? + 1)?;
            if lifecycle.custom_destructor && lifecycle.partial_transfer {
                return Err(err(
                    Category::PartialTransfer,
                    "custom destructor eligibility",
                ));
            }
            let serial = d.fresh()?;
            d.constructions += 1;
            d.places[i].state = State::Constructing(serial);
            d.places[i].selected = variant;
            d.places[i].lifecycle = lifecycle;
            d.places[i].journal.clear();
            d.touch(i)?;
            s.record_child(d, i)?;
            s.event(d, i, EventKind::Begin, Some(serial));
            Ok(ConstructionId {
                place: place.clone(),
                serial,
            })
        })
    }
    pub(super) fn evidence(&self, p: &Place, e: &Evidence) -> Result<Option<RawRepresentation>> {
        let ty = p.analysis.sum_query(&p.path)?.node.unwrap().identity();
        match e {
            Evidence::Primitive(raw) => {
                validity::validate(ty, self.universe.target(), *raw)?;
                Ok(Some(*raw))
            }
            Evidence::Trusted(reason) if !reason.is_empty() => Ok(None),
            _ => Err(err(Category::Evidence, "empty trusted assertion")),
        }
    }
    pub(super) fn establish_value(
        &self,
        d: &mut Data,
        i: usize,
        raw: Option<RawRepresentation>,
    ) -> Result<ValueId> {
        let serial = d.fresh()?;
        d.places[i].state = State::Initialized(serial);
        d.places[i].raw = raw;
        if d.places[i].lifecycle.resource || d.places[i].lifecycle.custom_destructor {
            let o = d.obligations.len();
            d.obligations.push(Obligation {
                owner: i,
                discharged: false,
            });
            d.places[i].obligation = Some(o);
        }
        d.touch(i)?;
        self.record_child(d, i)?;
        Ok(ValueId {
            place: self.id(i),
            serial,
        })
    }
    pub fn initialize(
        &mut self,
        place: &PlaceId,
        a: &Assumption,
        e: Evidence,
        lifecycle: Lifecycle,
    ) -> Result<ValueId> {
        self.edit(|s, d, _w| {
            let i = s.authorize(d, place, a, Operation::Initialize)?;
            s.may_start(d, i)?;
            let p = &d.places[i];
            let node = p.analysis.sum_query(&p.path)?.node.unwrap();
            if !matches!(
                node.representation(),
                Representation::Primitive(_)
                    | Representation::Pointer { .. }
                    | Representation::SequenceView { .. }
            ) {
                return Err(err(
                    Category::Construction,
                    "aggregate requires construction commitment",
                ));
            }
            let raw = s.evidence(p, &e)?;
            if lifecycle.partial_transfer {
                return Err(err(Category::PartialTransfer, "scalar partial transfer"));
            }
            d.places[i].lifecycle = lifecycle;
            let v = s.establish_value(d, i, raw)?;
            s.event(d, i, EventKind::Initialize, Some(v.serial));
            Ok(v)
        })
    }
    pub fn commit(
        &mut self,
        c: &ConstructionId,
        a: &Assumption,
        reason: &'static str,
    ) -> Result<ValueId> {
        self.edit(|s, d, w| {
            let i = s.construction_index(d, c)?;
            s.authorize(d, &c.place, a, Operation::Commit)?;
            if reason.is_empty() {
                return Err(err(
                    Category::Evidence,
                    "complete construction invariant assertion",
                ));
            }
            let p = &d.places[i];
            let n = s.count(p, p.selected)?;
            w.charge(n + 1)?;
            for j in 0..n {
                let child = p
                    .children
                    .get(&Self::key(p, j))
                    .ok_or_else(|| err(Category::Incomplete, "missing component"))?;
                if !matches!(d.places[*child].state, State::Initialized(_)) {
                    return Err(err(Category::Incomplete, "incomplete child"));
                }
            }
            let v = s.establish_value(d, i, None)?;
            s.event(d, i, EventKind::Commit, Some(v.serial));
            Ok(v)
        })
    }
    pub fn observe(&self, p: &PlaceId) -> Result<ValueId> {
        let i = self.index(&self.data, p)?;
        match self.data.places[i].state {
            State::Initialized(serial) => Ok(ValueId {
                place: p.clone(),
                serial,
            }),
            _ => Err(err(Category::Unavailable, "complete value required")),
        }
    }
    pub(super) fn value_index(&self, d: &Data, v: &ValueId) -> Result<usize> {
        let i = self.index(d, &v.place)?;
        if !matches!(d.places[i].state,State::Initialized(serial) if serial==v.serial) {
            return Err(err(Category::ExpiredValue, "occupation ended"));
        }
        Ok(i)
    }
    pub fn validate_value(&self, v: &ValueId) -> Result<()> {
        self.value_index(&self.data, v)?;
        Ok(())
    }
    pub fn selected_variant(&self, p: &PlaceId) -> Result<Option<usize>> {
        let i = self.index(&self.data, p)?;
        Ok(self.data.places[i].selected)
    }
    pub fn raw_value(&self, v: &ValueId) -> Result<Option<RawRepresentation>> {
        Ok(self.data.places[self.value_index(&self.data, v)?].raw)
    }
}
