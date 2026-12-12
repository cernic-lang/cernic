use super::*;
#[derive(Clone, Debug)]
pub(super) struct Preparation {
    pub(super) active: bool,
    pub(super) temporary: usize,
    pub(super) destination: usize,
    serial: u64,
    old: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparationId {
    token: Token,
    index: usize,
    serial: u64,
}
impl StorageModel<'_, '_> {
    /// A precomputed candidate trace is committed atomically with all state.
    /// Capacity errors leave the original responsibilities and trace untouched.
    pub(super) fn cleanup(&self, d: &mut Data, i: usize, w: &mut Work) -> Result<()> {
        w.charge(1)?;
        self.index(d, &self.id(i))?;
        let complete = matches!(d.places[i].state, State::Initialized(_));
        if matches!(d.places[i].state, State::Vacant) {
            return Ok(());
        }
        if complete && d.places[i].lifecycle.custom_destructor {
            self.event(d, i, EventKind::CustomDestroy, None);
        }
        let children: Vec<usize> = if matches!(d.places[i].state, State::Constructing(_)) {
            d.places[i].journal.iter().rev().copied().collect()
        } else {
            d.places[i]
                .children
                .values()
                .rev()
                .copied()
                .filter(|&j| !matches!(d.places[j].state, State::Vacant))
                .collect()
        };
        for child in children {
            self.cleanup(d, child, w)?;
        }
        if let Some(o) = d.places[i].obligation {
            let record = &mut d.obligations[o];
            if record.discharged || record.owner != i {
                return Err(err(Category::Obligation, "invalid discharge"));
            }
            record.discharged = true;
            self.event(d, i, EventKind::Discharge, Some(o as u64));
        }
        if complete {
            self.event(d, i, EventKind::Destroy, None);
        }
        d.places[i].state = State::Vacant;
        d.places[i].obligation = None;
        d.places[i].selected = None;
        d.places[i].raw = None;
        d.places[i].journal.clear();
        d.touch(i)?;
        Ok(())
    }
    pub fn destroy(&mut self, v: &ValueId, a: &Assumption) -> Result<()> {
        self.edit(|s, d, w| {
            let i = s.value_index(d, v)?;
            s.authorize(d, &v.place, a, Operation::Destroy)?;
            if d.places[i].parent.is_some() || d.places[i].sequence.is_some() {
                return Err(err(
                    Category::PartialTransfer,
                    "destroy through owning parent or prefix",
                ));
            }
            s.cleanup(d, i, w)
        })
    }
    pub fn destroy_partial(&mut self, p: &PlaceId, a: &Assumption) -> Result<()> {
        self.edit(|s, d, w| {
            let i = s.authorize(d, p, a, Operation::Destroy)?;
            if !matches!(d.places[i].state, State::Partial(_)) || d.places[i].parent.is_some() {
                return Err(err(Category::Unavailable, "partial root required"));
            }
            s.cleanup(d, i, w)
        })
    }
    pub fn fail(&mut self, c: &ConstructionId, a: &Assumption) -> Result<()> {
        self.edit(|s, d, w| {
            let i = s.construction_index(d, c)?;
            s.authorize(d, &c.place, a, Operation::Fail)?;
            s.cleanup(d, i, w)?;
            if let Some(parent) = d.places[i].parent {
                d.places[parent].journal.retain(|&child| child != i);
                d.touch(parent)?;
            }
            s.event(d, i, EventKind::Fail, Some(c.serial));
            Ok(())
        })
    }
    pub(super) fn transfer_preconditions(
        &self,
        d: &Data,
        source: usize,
        destination: usize,
    ) -> Result<()> {
        if source == destination || !matches!(d.places[destination].state, State::Vacant) {
            return Err(err(
                Category::Transfer,
                "vacant independent destination required",
            ));
        }
        if d.places[destination].parent.is_some() || d.places[destination].sequence.is_some() {
            return Err(err(Category::Transfer, "destination root required"));
        }
        let a = &d.places[source];
        let b = &d.places[destination];
        if a.analysis.sum_query(&a.path)?.node.unwrap().identity()
            != b.analysis.sum_query(&b.path)?.node.unwrap().identity()
        {
            return Err(err(Category::Transfer, "canonical type mismatch"));
        }
        Ok(())
    }
    pub(super) fn transfer_tree(
        &self,
        d: &mut Data,
        source: usize,
        destination: usize,
        w: &mut Work,
    ) -> Result<ValueId> {
        w.charge(1)?;
        if !matches!(d.places[source].state, State::Initialized(_)) {
            return Err(err(
                Category::Unavailable,
                "transfer requires complete child",
            ));
        }
        let old = d.places[source].clone();
        let serial = d.fresh()?;
        d.places[destination].selected = old.selected;
        d.places[destination].lifecycle = old.lifecycle;
        d.places[destination].raw = old.raw;
        d.places[destination].obligation = old.obligation;
        d.places[destination].state = State::Initialized(serial);
        if let Some(o) = old.obligation {
            if d.obligations[o].discharged || d.obligations[o].owner != source {
                return Err(err(Category::Obligation, "transfer owner"));
            }
            d.obligations[o].owner = destination;
        }
        for (&key, &child) in &old.children {
            if matches!(d.places[child].state, State::Vacant) {
                continue;
            }
            w.charge(1)?;
            let next = if let Some(&next) = d.places[destination].children.get(&key) {
                next
            } else {
                let mut path = d.places[destination].path.clone();
                path.extend_from_slice(&d.places[child].path[old.path.len()..]);
                if path.len() > self.limits.depth {
                    return Err(err(Category::Resource, "transferred path"));
                }
                let analysis = d.places[destination].analysis.clone();
                let q = analysis.sum_query(&path)?;
                let base = d.places[destination].pointer.address()
                    - analysis.sum_query(&d.places[destination].path)?.offset;
                let pointer = self
                    .universe
                    .derive_with_address(&d.places[destination].pointer, base + q.offset)?;
                self.check_numerical(&pointer, q.layout)?;
                let n = d.places.len();
                d.places.push(Place {
                    analysis,
                    path,
                    pointer,
                    parent: Some(destination),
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
                });
                d.places[destination].children.insert(key, n);
                n
            };
            self.transfer_tree(d, child, next, w)?;
        }
        d.places[source].state = State::Vacant;
        d.places[source].obligation = None;
        d.places[source].raw = None;
        d.places[source].selected = None;
        d.places[source].journal.clear();
        d.touch(source)?;
        d.touch(destination)?;
        self.event(d, source, EventKind::TransferOut, None);
        self.event(d, destination, EventKind::TransferIn, Some(serial));
        Ok(ValueId {
            place: self.id(destination),
            serial,
        })
    }
    pub fn transfer(
        &mut self,
        v: &ValueId,
        destination: &PlaceId,
        source_authority: &Assumption,
        destination_authority: &Assumption,
    ) -> Result<ValueId> {
        self.edit(|s, d, w| {
            let source = s.value_index(d, v)?;
            s.authorize(d, &v.place, source_authority, Operation::Transfer)?;
            let dest = s.authorize(d, destination, destination_authority, Operation::Transfer)?;
            if d.places[source].sequence.is_some() {
                return Err(err(Category::Boundary, "use prefix transfer"));
            }
            s.transfer_preconditions(d, source, dest)?;
            let mut current = d.places[source].parent;
            while let Some(i) = current {
                w.charge(1)?;
                let serial = match d.places[i].state {
                    State::Initialized(serial) | State::Partial(serial) => serial,
                    _ => {
                        return Err(err(
                            Category::PartialTransfer,
                            "ancestor eligibility not established",
                        ))
                    }
                };
                if !d.places[i].lifecycle.partial_transfer
                    || d.places[i].lifecycle.custom_destructor
                    || d.places[i].obligation.is_some()
                {
                    return Err(err(
                        Category::PartialTransfer,
                        "ancestor eligibility not established",
                    ));
                }
                d.places[i].state = State::Partial(serial);
                d.touch(i)?;
                current = d.places[i].parent;
            }
            s.transfer_tree(d, source, dest, w)
        })
    }
    pub fn reserve_replacement(
        &mut self,
        v: &ValueId,
        temporary: &PlaceId,
        a: &Assumption,
    ) -> Result<PreparationId> {
        self.edit(|s, d, _w| {
            let dest = s.value_index(d, v)?;
            s.authorize(d, &v.place, a, Operation::Replace)?;
            let temp = s.index(d, temporary)?;
            s.transfer_preconditions(d, dest, temp)?;
            if d.places[dest].parent.is_some()
                || d.places[dest].sequence.is_some()
                || d.preparations
                    .iter()
                    .any(|p| p.active && p.temporary == temp)
            {
                return Err(err(
                    Category::Replacement,
                    "independent unreserved roots required",
                ));
            }
            let serial = d.fresh()?;
            d.constructions += 1;
            let index = d.preparations.len();
            d.preparations.push(Preparation {
                active: true,
                temporary: temp,
                destination: dest,
                serial,
                old: v.serial,
            });
            d.places[dest].reservation = Some(serial);
            d.touch(dest)?;
            s.event(d, dest, EventKind::Reserve, Some(serial));
            Ok(PreparationId {
                token: s.token.clone(),
                index,
                serial,
            })
        })
    }
    fn preparation(&self, d: &Data, p: &PreparationId) -> Result<Preparation> {
        if p.token != self.token {
            return Err(err(Category::Replacement, "foreign preparation"));
        }
        let record = d
            .preparations
            .get(p.index)
            .ok_or_else(|| err(Category::Replacement, "unknown preparation"))?;
        if !record.active
            || record.serial != p.serial
            || d.places[record.destination].reservation != Some(p.serial)
            || !matches!(d.places[record.destination].state,State::Initialized(v) if v==record.old)
        {
            return Err(err(Category::Replacement, "expired preparation"));
        }
        self.index(d, &self.id(record.destination))?;
        self.index(d, &self.id(record.temporary))?;
        Ok(record.clone())
    }
    pub fn commit_replacement(&mut self, p: &PreparationId) -> Result<ValueId> {
        self.edit(|s, d, w| {
            let record = s.preparation(d, p)?;
            if !matches!(d.places[record.temporary].state, State::Initialized(_)) {
                return Err(err(Category::Incomplete, "replacement not prepared"));
            }
            // This entire candidate, including identities, events and obligation
            // routing, is validated before edit installs it. No public callback
            // or recoverable commitment boundary exists between these events.
            s.event(d, record.temporary, EventKind::Prepared, Some(p.serial));
            s.event(d, record.destination, EventKind::Activate, Some(p.serial));
            s.cleanup(d, record.destination, w)?;
            let v = s.transfer_tree(d, record.temporary, record.destination, w)?;
            s.event(d, record.destination, EventKind::Install, Some(v.serial));
            d.places[record.destination].reservation = None;
            d.preparations[p.index].active = false;
            Ok(v)
        })
    }
    pub fn fail_replacement(&mut self, p: &PreparationId) -> Result<()> {
        self.edit(|s, d, w| {
            let record = s.preparation(d, p)?;
            s.cleanup(d, record.temporary, w)?;
            d.places[record.destination].reservation = None;
            d.touch(record.destination)?;
            d.preparations[p.index].active = false;
            s.event(d, record.destination, EventKind::Cancel, Some(p.serial));
            Ok(())
        })
    }
    pub fn mutate(
        &mut self,
        v: &ValueId,
        a: &Assumption,
        raw: crate::representation::validity::RawRepresentation,
    ) -> Result<()> {
        self.edit(|s, d, _w| {
            let i = s.value_index(d, v)?;
            s.authorize(d, &v.place, a, Operation::Mutate)?;
            let new = s.evidence(&d.places[i], &Evidence::Primitive(raw))?;
            d.places[i].raw = new;
            d.touch(i)?;
            s.event(d, i, EventKind::Mutate, Some(v.serial));
            Ok(())
        })
    }
    /// Independently inspect retained responsibilities; never grants authority.
    pub fn check_invariants(&self) -> Result<()> {
        let d = &self.data;
        let mut w = Work {
            remaining: self.limits.work,
        };
        let mut identities = std::collections::BTreeSet::new();
        for (i, p) in d.places.iter().enumerate() {
            w.charge(1)?;
            if let State::Initialized(serial)
            | State::Constructing(serial)
            | State::Partial(serial) = p.state
            {
                if !identities.insert(serial) {
                    return Err(err(Category::Inconsistent, "duplicate current occupation"));
                }
            }
            if !matches!(p.state, State::Vacant) {
                self.index(d, &self.id(i))?;
            }
            if let Some(o) = p.obligation {
                if d.obligations[o].owner != i
                    || d.obligations[o].discharged
                    || !matches!(p.state, State::Initialized(_))
                {
                    return Err(err(Category::Inconsistent, "obligation owner"));
                }
            }
            if matches!(p.state, State::Initialized(_)) {
                if let Ok(n) = self.count(p, p.selected) {
                    for j in 0..n {
                        w.charge(1)?;
                        let Some(&child) = p.children.get(&Self::key(p, j)) else {
                            return Err(err(
                                Category::Inconsistent,
                                "complete parent missing child",
                            ));
                        };
                        if !matches!(d.places[child].state, State::Initialized(_)) {
                            return Err(err(
                                Category::Inconsistent,
                                "complete parent vacant child",
                            ));
                        }
                    }
                }
            }
        }
        for (i, o) in d.obligations.iter().enumerate() {
            w.charge(1)?;
            if !o.discharged && d.places[o.owner].obligation != Some(i) {
                return Err(err(Category::Inconsistent, "lost obligation"));
            }
            w.charge(d.events.len())?;
            let count = d
                .events
                .iter()
                .filter(|e| e.kind == EventKind::Discharge && e.identity == Some(i as u64))
                .count();
            if count != usize::from(o.discharged) {
                return Err(err(Category::Inconsistent, "discharge multiplicity"));
            }
        }
        for seq in &d.sequences {
            seq.check(&d.places, &mut w)?;
        }
        Ok(())
    }
}
