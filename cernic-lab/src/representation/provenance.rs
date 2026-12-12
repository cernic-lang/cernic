//! Abstract numerical storage model. No native memory, allocation, initialization,
//! ownership, loans or access authority. Handles are local, nonpersistent identities.
use super::{
    layout::ValidatedLayout,
    pointer::*,
    storage::{repeat_layout, RepeatedStorage},
    target::Target,
};
use crate::PointerKind;
use std::rc::Rc;

#[derive(Clone, Debug)]
struct Token(Rc<()>);
impl PartialEq for Token {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Token {}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageId {
    token: Token,
    index: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceId {
    token: Token,
    index: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Internal,
    TrustedExternal,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageState {
    Live,
    Ended,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageRecord {
    base: u64,
    extent: u64,
    alignment: u64,
    state: StorageState,
    origin: Origin,
}
impl StorageRecord {
    pub fn base(&self) -> u64 {
        self.base
    }
    pub fn extent(&self) -> u64 {
        self.extent
    }
    pub fn alignment(&self) -> u64 {
        self.alignment
    }
    pub fn state(&self) -> StorageState {
        self.state
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
    pub fn range(&self) -> Range {
        Range {
            start: self.base.into(),
            end: u128::from(self.base) + u128::from(self.extent),
        }
    }
}
/// Absolute half-open byte range. Empty endpoints are contained inclusively.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    start: u128,
    end: u128,
}
impl Range {
    pub fn new(start: u128, end: u128) -> Result<Self> {
        if start > end {
            return Err(PointerError::Range {
                start,
                end,
                parent_start: start,
                parent_end: end,
            });
        }
        Ok(Self { start, end })
    }
    pub fn start(self) -> u128 {
        self.start
    }
    pub fn end(self) -> u128 {
        self.end
    }
    pub fn contains(self, child: Self) -> bool {
        self.start <= child.start && child.end <= self.end
    }
    fn require(self, child: Self) -> Result<()> {
        if self.contains(child) {
            Ok(())
        } else {
            Err(PointerError::Range {
                start: child.start,
                end: child.end,
                parent_start: self.start,
                parent_end: self.end,
            })
        }
    }
    fn contains_position(self, address: u64) -> Result<()> {
        self.require(Self {
            start: address.into(),
            end: address.into(),
        })
    }
    fn overlaps(self, b: Self) -> bool {
        self.start < self.end && b.start < b.end && self.start < b.end && b.start < self.end
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restriction {
    Read,
    Mutable,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relationship {
    Null,
    AddressOnly,
    Storage { id: StorageId, permitted: Range },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbstractPointer {
    token: Token,
    address: u64,
    kind: PointerKind,
    relationship: Relationship,
    restriction: Restriction,
    depth: usize,
    sequence: Option<(SequenceId, u64)>,
}
impl AbstractPointer {
    /// Extracted number contains no provenance token.
    pub fn address(&self) -> u64 {
        self.address
    }
    pub fn kind(&self) -> PointerKind {
        self.kind
    }
    pub fn relationship(&self) -> &Relationship {
        &self.relationship
    }
    pub fn restriction(&self) -> Restriction {
        self.restriction
    }
    pub fn derivation_depth(&self) -> usize {
        self.depth
    }
    pub fn logical_position(&self) -> Option<u64> {
        self.sequence.as_ref().map(|s| s.1)
    }
    pub fn sequence_id(&self) -> Option<&SequenceId> {
        self.sequence.as_ref().map(|s| &s.0)
    }
    pub fn numerical_compare(&self, other: &Self) -> std::cmp::Ordering {
        self.address.cmp(&other.address)
    }
}
#[derive(Clone, Debug)]
struct SequenceRecord {
    storage: StorageId,
    base: u64,
    repeated: RepeatedStorage,
}
#[derive(Clone, Copy, Debug)]
pub struct ProvenanceLimits {
    pub storage: usize,
    pub sequences: usize,
    pub derivation_depth: usize,
    pub work: usize,
}
impl Default for ProvenanceLimits {
    fn default() -> Self {
        Self {
            storage: 4096,
            sequences: 4096,
            derivation_depth: 64,
            work: 100_000,
        }
    }
}
impl ProvenanceLimits {
    fn validate(self) -> Result<Self> {
        for (name, v, max) in [
            ("storage", self.storage, 4096),
            ("sequences", self.sequences, 4096),
            ("derivation_depth", self.derivation_depth, 64),
            ("work", self.work, 1_000_000),
        ] {
            if v == 0 || v > max {
                return Err(PointerError::Resource {
                    resource: name,
                    limit: max,
                });
            }
        }
        Ok(self)
    }
}
struct Work {
    remaining: usize,
    limit: usize,
}
impl Work {
    fn charge(&mut self) -> Result<()> {
        if self.remaining == 0 {
            return Err(PointerError::Resource {
                resource: "operation work",
                limit: self.limit,
            });
        }
        self.remaining -= 1;
        Ok(())
    }
}
/// No Clone: moving preserves a universe, constructing another always isolates it.
pub struct Universe {
    token: Token,
    target: Target,
    limits: ProvenanceLimits,
    records: Vec<StorageRecord>,
    sequences: Vec<SequenceRecord>,
}
/// Snapshot only. No API accepts this as authority or as reusable liveness proof.
#[derive(Clone, Debug)]
pub struct NumericalPrerequisites {
    storage: StorageId,
    origin: Origin,
    address: u64,
    extent: u64,
}
impl NumericalPrerequisites {
    pub fn storage(&self) -> &StorageId {
        &self.storage
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
    pub fn address(&self) -> u64 {
        self.address
    }
    pub fn extent(&self) -> u64 {
        self.extent
    }
    pub fn unverified_obligations(&self) -> &'static [&'static str] {
        &[
            "actual memory existence",
            "initialization",
            "typed validity",
            "ownership",
            "read authorization",
            "write authorization",
            "borrow exclusivity",
            "lifetime after snapshot",
        ]
    }
}
pub fn is_aligned(address: u64, alignment: u64) -> Result<bool> {
    if !alignment.is_power_of_two() {
        return Err(PointerError::Alignment { address, alignment });
    }
    Ok(address & (alignment - 1) == 0)
}
impl Universe {
    pub fn new(target: Target, limits: ProvenanceLimits) -> Result<Self> {
        // Reject stale/inconsistent complete target state from legacy builder combinations.
        target.complete_configuration().validate()?;
        Ok(Self {
            token: Token(Rc::new(())),
            target,
            limits: limits.validate()?,
            records: vec![],
            sequences: vec![],
        })
    }
    pub fn target(&self) -> &Target {
        &self.target
    }
    pub fn storage_count(&self) -> usize {
        self.records.len()
    }
    pub fn sequence_count(&self) -> usize {
        self.sequences.len()
    }
    fn work(&self) -> Result<Work> {
        let mut b = Work {
            remaining: self.limits.work,
            limit: self.limits.work,
        };
        b.charge()?;
        Ok(b)
    }
    fn same(&self, t: &Token, b: &mut Work) -> Result<()> {
        b.charge()?;
        if self.token != *t {
            Err(PointerError::Universe)
        } else {
            Ok(())
        }
    }
    fn record<'a>(&'a self, id: &StorageId, b: &mut Work) -> Result<&'a StorageRecord> {
        self.same(&id.token, b)?;
        b.charge()?;
        self.records
            .get(id.index)
            .ok_or(PointerError::UnknownStorage(id.index))
    }
    fn live<'a>(&'a self, id: &StorageId, b: &mut Work) -> Result<&'a StorageRecord> {
        let r = self.record(id, b)?;
        b.charge()?;
        if r.state != StorageState::Live {
            Err(PointerError::Expired(id.index))
        } else {
            Ok(r)
        }
    }
    pub fn storage_record(&self, id: &StorageId) -> Result<&StorageRecord> {
        self.record(id, &mut self.work()?)
    }
    pub fn establish(
        &mut self,
        base: u64,
        extent: u64,
        alignment: u64,
        origin: Origin,
    ) -> Result<StorageId> {
        let mut b = self.work()?;
        check_address(
            base.into(),
            self.target.pointer_configuration().address_bits,
        )?;
        b.charge()?;
        if !alignment.is_power_of_two()
            || alignment > self.target.layout_limits().max_alignment()
            || !is_aligned(base, alignment)?
        {
            return Err(PointerError::Storage {
                reason: "alignment",
                base,
                extent,
            });
        }
        self.target.layout_limits().check_size(extent)?;
        let end = u128::from(base) + u128::from(extent);
        if end > (1u128 << self.target.pointer_configuration().address_bits) {
            return Err(PointerError::Storage {
                reason: "address interval",
                base,
                extent,
            });
        }
        let range = Range {
            start: base.into(),
            end,
        };
        for (i, r) in self.records.iter().enumerate() {
            b.charge()?;
            if r.state == StorageState::Live && range.overlaps(r.range()) {
                return Err(PointerError::Overlap {
                    existing: i,
                    base,
                    extent,
                });
            }
        }
        let index = self.records.len();
        if index.checked_add(1).is_none() || index >= self.limits.storage {
            return Err(PointerError::Resource {
                resource: "storage records",
                limit: self.limits.storage,
            });
        }
        b.charge()?;
        self.records.push(StorageRecord {
            base,
            extent,
            alignment,
            state: StorageState::Live,
            origin,
        });
        Ok(StorageId {
            token: self.token.clone(),
            index,
        })
    }
    pub fn end(&mut self, id: &StorageId) -> Result<()> {
        let mut b = self.work()?;
        self.live(id, &mut b)?;
        b.charge()?;
        self.records[id.index].state = StorageState::Ended;
        Ok(())
    }
    fn category(&self, kind: PointerKind, restriction: Restriction, b: &mut Work) -> Result<()> {
        b.charge()?;
        pointer_layout(&self.target, kind)?;
        if restriction == Restriction::Mutable
            && matches!(kind, PointerKind::ReadReference | PointerKind::RawRead)
        {
            return Err(PointerError::Restriction);
        }
        Ok(())
    }
    fn is_null(&self, address: u64) -> bool {
        self.target
            .pointer_configuration()
            .encoding
            .is_some_and(|e| e.null == address)
    }
    pub fn address_only(&self, address: u64, kind: PointerKind) -> Result<AbstractPointer> {
        let mut b = self.work()?;
        self.category(kind, Restriction::Read, &mut b)?;
        check_address(
            address.into(),
            self.target.pointer_configuration().address_bits,
        )?;
        // Constructing references from addresses alone is not part of this model.
        if kind.is_reference() {
            return Err(PointerError::AddressConversion);
        }
        Ok(AbstractPointer {
            token: self.token.clone(),
            address,
            kind,
            relationship: if self.is_null(address) {
                Relationship::Null
            } else {
                Relationship::AddressOnly
            },
            restriction: Restriction::Read,
            depth: 0,
            sequence: None,
        })
    }
    pub fn pointer(
        &self,
        id: &StorageId,
        address: u64,
        kind: PointerKind,
        restriction: Restriction,
    ) -> Result<AbstractPointer> {
        let mut b = self.work()?;
        let r = self.live(id, &mut b)?;
        self.category(kind, restriction, &mut b)?;
        check_address(
            address.into(),
            self.target.pointer_configuration().address_bits,
        )?;
        if self.is_null(address) {
            return Err(PointerError::Null);
        }
        b.charge()?;
        r.range().contains_position(address)?;
        Ok(AbstractPointer {
            token: self.token.clone(),
            address,
            kind,
            relationship: Relationship::Storage {
                id: id.clone(),
                permitted: r.range(),
            },
            restriction,
            depth: 0,
            sequence: None,
        })
    }
    fn relationship<'a>(
        &'a self,
        p: &AbstractPointer,
        b: &mut Work,
    ) -> Result<(&'a StorageRecord, StorageId, Range)> {
        self.same(&p.token, b)?;
        match &p.relationship {
            Relationship::Null => Err(PointerError::Null),
            Relationship::AddressOnly => Err(PointerError::MissingProvenance),
            Relationship::Storage { id, permitted } => {
                let r = self.live(id, b)?;
                Ok((r, id.clone(), *permitted))
            }
        }
    }
    fn depth(&self, p: &AbstractPointer, b: &mut Work) -> Result<usize> {
        b.charge()?;
        let d = p.depth.checked_add(1).ok_or(PointerError::Resource {
            resource: "derivation depth",
            limit: self.limits.derivation_depth,
        })?;
        if d > self.limits.derivation_depth {
            return Err(PointerError::Resource {
                resource: "derivation depth",
                limit: self.limits.derivation_depth,
            });
        }
        Ok(d)
    }
    pub fn derive(
        &self,
        p: &AbstractPointer,
        range: Range,
        address: u64,
        restriction: Restriction,
    ) -> Result<AbstractPointer> {
        self.derive_inner(p, range, address, restriction, &mut self.work()?)
    }
    fn derive_inner(
        &self,
        p: &AbstractPointer,
        range: Range,
        address: u64,
        restriction: Restriction,
        b: &mut Work,
    ) -> Result<AbstractPointer> {
        let (_, id, parent) = self.relationship(p, b)?;
        let depth = self.depth(p, b)?;
        if p.restriction == Restriction::Read && restriction == Restriction::Mutable {
            return Err(PointerError::Restriction);
        }
        self.category(p.kind, restriction, b)?;
        b.charge()?;
        parent.require(range)?;
        check_address(
            address.into(),
            self.target.pointer_configuration().address_bits,
        )?;
        if self.is_null(address) {
            return Err(PointerError::Null);
        }
        range.contains_position(address)?;
        let sequence = self.position_for_address(p, address, b)?;
        Ok(AbstractPointer {
            token: self.token.clone(),
            address,
            kind: p.kind,
            relationship: Relationship::Storage {
                id,
                permitted: range,
            },
            restriction,
            depth,
            sequence,
        })
    }
    pub fn derive_with_address(
        &self,
        p: &AbstractPointer,
        address: u64,
    ) -> Result<AbstractPointer> {
        let mut b = self.work()?;
        let (_, _, range) = self.relationship(p, &mut b)?;
        b.charge()?;
        self.derive_inner(p, range, address, p.restriction, &mut b)
    }
    fn sequence<'a>(&'a self, id: &SequenceId, b: &mut Work) -> Result<&'a SequenceRecord> {
        self.same(&id.token, b)?;
        b.charge()?;
        self.sequences.get(id.index).ok_or(PointerError::Sequence)
    }
    fn position_for_address(
        &self,
        p: &AbstractPointer,
        address: u64,
        b: &mut Work,
    ) -> Result<Option<(SequenceId, u64)>> {
        let Some((id, position)) = &p.sequence else {
            return Ok(None);
        };
        let s = self.sequence(id, b)?;
        b.charge()?;
        if address == p.address {
            return Ok(Some((id.clone(), *position)));
        }
        let stride = s.repeated.element().stride();
        if stride == 0 || address < s.base || !(address - s.base).is_multiple_of(stride) {
            return Err(PointerError::AddressConversion);
        }
        let pos = (address - s.base) / stride;
        if pos > s.repeated.count() {
            return Err(PointerError::Position {
                position: pos.into(),
                count: s.repeated.count(),
            });
        }
        Ok(Some((id.clone(), pos)))
    }
    pub fn establish_sequence(
        &mut self,
        p: &AbstractPointer,
        element: ValidatedLayout,
        count: u64,
    ) -> Result<AbstractPointer> {
        let mut b = self.work()?;
        let (_, storage, range) = self.relationship(p, &mut b)?;
        b.charge()?;
        // Ordinary establishment requires an independent storage relationship.
        // Replacing sequence metadata would discard logical bounds, including
        // ending boundaries. Subsequence derivation needs a separate contract.
        if p.sequence.is_some() {
            return Err(PointerError::Sequence);
        }
        let depth = self.depth(p, &mut b)?;
        let repeated = repeat_layout(&element, count, self.target.layout_limits())?;
        if !is_aligned(p.address, element.alignment())? {
            return Err(PointerError::Alignment {
                address: p.address,
                alignment: element.alignment(),
            });
        }
        range.require(Range {
            start: p.address.into(),
            end: u128::from(p.address) + u128::from(repeated.extent()),
        })?;
        let index = self.sequences.len();
        if index.checked_add(1).is_none() || index >= self.limits.sequences {
            return Err(PointerError::Resource {
                resource: "sequence records",
                limit: self.limits.sequences,
            });
        }
        b.charge()?;
        self.sequences.push(SequenceRecord {
            storage,
            base: p.address,
            repeated,
        });
        let mut q = p.clone();
        q.depth = depth;
        q.sequence = Some((
            SequenceId {
                token: self.token.clone(),
                index,
            },
            0,
        ));
        Ok(q)
    }
    pub fn move_elements(&self, p: &AbstractPointer, delta: i128) -> Result<AbstractPointer> {
        let mut b = self.work()?;
        let (_, storage, range) = self.relationship(p, &mut b)?;
        let depth = self.depth(p, &mut b)?;
        let (id, pos) = p.sequence.as_ref().ok_or(PointerError::Sequence)?;
        let s = self.sequence(id, &mut b)?;
        if s.storage != storage {
            return Err(PointerError::Sequence);
        }
        b.charge()?;
        let displacement = checked_displacement(s.repeated.element().stride(), delta)?;
        let position = i128::from(*pos)
            .checked_add(delta)
            .ok_or(PointerError::Position {
                position: delta,
                count: s.repeated.count(),
            })?;
        if position < 0 || position > i128::from(s.repeated.count()) {
            return Err(PointerError::Position {
                position,
                count: s.repeated.count(),
            });
        }
        let address = checked_address_add(
            p.address,
            displacement,
            self.target.pointer_configuration().address_bits,
        )?;
        if self.is_null(address) {
            return Err(PointerError::Null);
        }
        b.charge()?;
        range.contains_position(address)?;
        let mut q = p.clone();
        q.address = address;
        q.depth = depth;
        q.sequence = Some((id.clone(), position as u64));
        Ok(q)
    }
    pub fn distance(&self, a: &AbstractPointer, bp: &AbstractPointer) -> Result<i128> {
        let mut b = self.work()?;
        self.relationship(a, &mut b)?;
        self.relationship(bp, &mut b)?;
        let (ai, ap) = a.sequence.as_ref().ok_or(PointerError::Sequence)?;
        let (bi, bpos) = bp.sequence.as_ref().ok_or(PointerError::Sequence)?;
        if ai != bi {
            return Err(PointerError::Sequence);
        }
        let s = self.sequence(ai, &mut b)?;
        b.charge()?;
        let result = i128::from(*bpos) - i128::from(*ap);
        if checked_displacement(s.repeated.element().stride(), result)?
            != i128::from(bp.address) - i128::from(a.address)
        {
            return Err(PointerError::Sequence);
        }
        Ok(result)
    }
    pub fn numerical_prerequisites(
        &self,
        p: &AbstractPointer,
        layout: ValidatedLayout,
    ) -> Result<NumericalPrerequisites> {
        let mut b = self.work()?;
        let (r, id, range) = self.relationship(p, &mut b)?;
        b.charge()?;
        layout.check_target(self.target.layout_limits())?;
        if let Some((id, pos)) = &p.sequence {
            let s = self.sequence(id, &mut b)?;
            if *pos == s.repeated.count() {
                return Err(PointerError::EndingBoundary);
            }
            if layout.size() > s.repeated.element().size() {
                return Err(PointerError::Range {
                    start: p.address.into(),
                    end: u128::from(p.address) + u128::from(layout.size()),
                    parent_start: p.address.into(),
                    parent_end: u128::from(p.address) + u128::from(s.repeated.element().size()),
                });
            }
        } else if u128::from(p.address) == range.end {
            return Err(PointerError::EndingBoundary);
        }
        if !is_aligned(p.address, layout.alignment())? {
            return Err(PointerError::Alignment {
                address: p.address,
                alignment: layout.alignment(),
            });
        }
        b.charge()?;
        range.require(Range {
            start: p.address.into(),
            end: u128::from(p.address) + u128::from(layout.size()),
        })?;
        Ok(NumericalPrerequisites {
            storage: id,
            origin: r.origin,
            address: p.address,
            extent: layout.size(),
        })
    }
}
