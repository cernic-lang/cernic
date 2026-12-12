use super::*;
use crate::representation::storage::repeat_layout;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sequence {
    token: Token,
    index: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequenceOperation {
    Append,
    Pop,
    Transfer,
    Cleanup,
}
#[derive(Clone, Debug)]
pub struct SequenceAssumption {
    sequence: Sequence,
    revision: u64,
    operation: SequenceOperation,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Membership {
    Initialized,
    Vacant,
    Ending,
}
#[derive(Clone, Debug)]
pub(super) struct Prefix {
    pointer: AbstractPointer,
    analysis: Rc<Analysis>,
    capacity: u64,
    len: u64,
    revision: u64,
    places: BTreeMap<u64, usize>,
}
impl Prefix {
    pub(super) fn retained_places(&self) -> usize {
        self.places.len()
    }
    pub(super) fn check(&self, places: &[Place], work: &mut Work) -> Result<()> {
        if self.len > self.capacity {
            return Err(err(Category::Inconsistent, "prefix length"));
        }
        let mut initialized = 0;
        for (&position, &i) in &self.places {
            work.charge(1)?;
            let expected = position < self.len;
            if matches!(places[i].state, State::Initialized(_)) != expected {
                return Err(err(Category::Inconsistent, "prefix membership"));
            }
            initialized += usize::from(expected);
        }
        if initialized as u64 != self.len {
            return Err(err(Category::Inconsistent, "missing prefix value records"));
        }
        Ok(())
    }
}
impl StorageModel<'_, '_> {
    pub fn establish_prefix(
        &mut self,
        p: &AbstractPointer,
        element: &Type,
        capacity: u64,
        a: &RootAssumption,
    ) -> Result<Sequence> {
        if a.token != self.token || a.pointer != *p {
            return Err(err(Category::Assumption, "prefix root scope"));
        }
        let analysis = Rc::new(
            Resolver::new(
                self.registry,
                self.universe.target(),
                self.policy,
                AnalysisLimits::default(),
            )?
            .with_sum_policy(self.sum_policy)
            .analyze(element)?,
        );
        let layout = analysis.root().layout();
        match analysis.root().representation() {
            Representation::Primitive(_) => {}
            Representation::Struct { fields, .. } | Representation::Tuple { fields, .. }
                if fields.is_empty() => {}
            _ => {
                return Err(err(
                    Category::Construction,
                    "prefix supports primitive or empty aggregate elements",
                ))
            }
        }
        let repeated = repeat_layout(&layout, capacity, self.universe.target().layout_limits())
            .map_err(PointerError::from)?;
        let storage = match p.relationship() {
            Relationship::Storage { id, .. } => id.clone(),
            _ => return Err(err(Category::Storage, "prefix provenance")),
        };
        let mut w = Work {
            remaining: self.limits.work,
        };
        self.charge_snapshot(&mut w)?;
        let mut candidate = self.data.clone();
        let start = u128::from(p.address());
        let end = start + u128::from(repeated.extent());
        self.check_overlap(&candidate, &storage, start, end, &mut w)?;
        candidate.roots.push(Root {
            storage,
            start,
            end,
        });
        self.capacity(&candidate)?;
        // All LAB-004 fallible checks precede the sole provenance mutation.
        // Universe itself validates before appending its sequence record.
        let pointer = self.universe.establish_sequence(p, layout, capacity)?;
        let index = candidate.sequences.len();
        candidate.sequences.push(Prefix {
            pointer,
            analysis,
            capacity,
            len: 0,
            revision: 0,
            places: BTreeMap::new(),
        });
        candidate.last_work = self.limits.work - w.remaining;
        candidate.maximum_work = candidate.maximum_work.max(candidate.last_work);
        self.data = candidate;
        Ok(Sequence {
            token: self.token.clone(),
            index,
        })
    }
    fn prefix_index(&self, d: &Data, seq: &Sequence) -> Result<usize> {
        if seq.token != self.token || seq.index >= d.sequences.len() {
            return Err(err(Category::Boundary, "foreign sequence"));
        }
        let p = &d.sequences[seq.index];
        let Relationship::Storage { id, .. } = p.pointer.relationship() else {
            return Err(err(Category::Inconsistent, "prefix storage"));
        };
        if self.universe.storage_record(id)?.state() != StorageState::Live {
            return Err(err(Category::Storage, "expired prefix storage"));
        }
        Ok(seq.index)
    }
    pub fn prefix_len(&self, seq: &Sequence) -> Result<u64> {
        Ok(self.data.sequences[self.prefix_index(&self.data, seq)?].len)
    }
    pub fn membership(&self, seq: &Sequence, position: u64) -> Result<Membership> {
        let p = &self.data.sequences[self.prefix_index(&self.data, seq)?];
        if position > p.capacity {
            return Err(err(Category::Boundary, "beyond capacity"));
        }
        Ok(if position == p.capacity {
            Membership::Ending
        } else if position < p.len {
            Membership::Initialized
        } else {
            Membership::Vacant
        })
    }
    pub fn assume_sequence(
        &self,
        seq: &Sequence,
        operation: SequenceOperation,
    ) -> Result<SequenceAssumption> {
        let i = self.prefix_index(&self.data, seq)?;
        Ok(SequenceAssumption {
            sequence: seq.clone(),
            revision: self.data.sequences[i].revision,
            operation,
        })
    }
    fn prefix_authorize(
        &self,
        d: &Data,
        seq: &Sequence,
        a: &SequenceAssumption,
        op: SequenceOperation,
    ) -> Result<usize> {
        let i = self.prefix_index(d, seq)?;
        if a.sequence != *seq || a.operation != op || a.revision != d.sequences[i].revision {
            return Err(err(Category::Assumption, "stale prefix assumption"));
        }
        Ok(i)
    }
    fn advance_prefix(d: &mut Data, i: usize) -> Result<()> {
        d.sequences[i].revision = d.sequences[i]
            .revision
            .checked_add(1)
            .ok_or_else(|| err(Category::IdentityExhausted, "prefix revision"))?;
        Ok(())
    }
    pub fn append(
        &mut self,
        seq: &Sequence,
        a: &SequenceAssumption,
        e: Evidence,
        lifecycle: Lifecycle,
    ) -> Result<ValueId> {
        self.edit(|s, d, w| {
            let i = s.prefix_authorize(d, seq, a, SequenceOperation::Append)?;
            w.charge(1)?;
            let p = &d.sequences[i];
            let position = p.len;
            if position >= p.capacity {
                return Err(err(Category::Boundary, "full or empty prefix"));
            }
            if lifecycle.partial_transfer {
                return Err(err(Category::PartialTransfer, "prefix element policy"));
            }
            let pointer = s.universe.move_elements(&p.pointer, i128::from(position))?;
            s.check_numerical(&pointer, p.analysis.root().layout())?;
            let pi = if let Some(&pi) = p.places.get(&position) {
                pi
            } else {
                let pi = d.places.len();
                d.places.push(Place {
                    analysis: p.analysis.clone(),
                    path: vec![],
                    pointer,
                    parent: None,
                    children: BTreeMap::new(),
                    state: State::Vacant,
                    revision: 0,
                    selected: None,
                    journal: vec![],
                    lifecycle: Lifecycle::default(),
                    obligation: None,
                    raw: None,
                    reservation: None,
                    sequence: Some((i, position)),
                });
                d.sequences[i].places.insert(position, pi);
                pi
            };
            if !matches!(d.places[pi].state, State::Vacant) {
                return Err(err(Category::Inconsistent, "prefix slot occupied"));
            }
            let raw = s.evidence(&d.places[pi], &e)?;
            d.places[pi].lifecycle = lifecycle;
            let v = s.establish_value(d, pi, raw)?;
            s.event(d, pi, EventKind::Initialize, Some(v.serial));
            d.sequences[i].len += 1;
            Self::advance_prefix(d, i)?;
            Ok(v)
        })
    }
    pub fn prefix_value(&self, seq: &Sequence, position: u64) -> Result<ValueId> {
        let p = &self.data.sequences[self.prefix_index(&self.data, seq)?];
        if position >= p.len {
            return Err(err(Category::Boundary, "not an initialized prefix element"));
        }
        let i = *p
            .places
            .get(&position)
            .ok_or_else(|| err(Category::Inconsistent, "prefix value evidence"))?;
        self.observe(&self.id(i))
    }
    pub fn prefix_pointer(&self, seq: &Sequence, position: u64) -> Result<AbstractPointer> {
        let p = &self.data.sequences[self.prefix_index(&self.data, seq)?];
        if position > p.capacity {
            return Err(err(Category::Boundary, "logical boundary"));
        }
        Ok(self
            .universe
            .move_elements(&p.pointer, i128::from(position))?)
    }
    pub fn pop(&mut self, seq: &Sequence, a: &SequenceAssumption) -> Result<()> {
        self.edit(|s, d, w| {
            let i = s.prefix_authorize(d, seq, a, SequenceOperation::Pop)?;
            s.pop_inner(d, i, w)
        })
    }
    fn pop_inner(&self, d: &mut Data, i: usize, w: &mut Work) -> Result<()> {
        let position = d.sequences[i]
            .len
            .checked_sub(1)
            .ok_or_else(|| err(Category::Boundary, "empty prefix"))?;
        let pi = d.sequences[i].places[&position];
        self.cleanup(d, pi, w)?;
        d.sequences[i].len = position;
        Self::advance_prefix(d, i)
    }
    pub fn cleanup_prefix(&mut self, seq: &Sequence, a: &SequenceAssumption) -> Result<()> {
        self.edit(|s, d, w| {
            let i = s.prefix_authorize(d, seq, a, SequenceOperation::Cleanup)?;
            while d.sequences[i].len > 0 {
                s.pop_inner(d, i, w)?;
            }
            Ok(())
        })
    }
    pub fn transfer_last(
        &mut self,
        seq: &Sequence,
        a: &SequenceAssumption,
        destination: &PlaceId,
        destination_authority: &Assumption,
    ) -> Result<ValueId> {
        self.edit(|s, d, w| {
            let i = s.prefix_authorize(d, seq, a, SequenceOperation::Transfer)?;
            let position = d.sequences[i]
                .len
                .checked_sub(1)
                .ok_or_else(|| err(Category::Boundary, "empty prefix"))?;
            let source = d.sequences[i].places[&position];
            let dest = s.authorize(d, destination, destination_authority, Operation::Transfer)?;
            s.transfer_preconditions(d, source, dest)?;
            let v = s.transfer_tree(d, source, dest, w)?;
            d.sequences[i].len = position;
            Self::advance_prefix(d, i)?;
            Ok(v)
        })
    }
}
