use crate::representation::{
    aggregate::{
        AggregateError, Analysis, AnalysisLimits, PlacementPolicy, Representation, Resolver,
        StructRegistry, SumPolicy, SumQueryStep,
    },
    layout::ValidatedLayout,
    pointer::PointerError,
    provenance::{
        AbstractPointer, Origin, ProvenanceLimits, Relationship, Restriction, StorageId,
        StorageState, Universe,
    },
    target::Target,
};
use crate::{CanonicalType, Type};
use std::{collections::BTreeMap, rc::Rc};
#[path = "construction.rs"]
mod construction;
pub use construction::Evidence;
#[path = "lifecycle.rs"]
mod lifecycle;
pub use lifecycle::PreparationId;
#[path = "sequences.rs"]
mod sequences;
pub use sequences::{Membership, Sequence, SequenceAssumption, SequenceOperation};
#[cfg(test)]
#[path = "identity_tests.rs"]
mod identity_tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Category {
    InvalidPlace,
    Storage,
    ConflictingRoot,
    UnknownPlace,
    Component,
    NotVacant,
    Unavailable,
    Incomplete,
    Construction,
    ExpiredConstruction,
    ExpiredValue,
    DuplicateComponent,
    Variant,
    Uninhabited,
    Evidence,
    ByteEvidence,
    Assumption,
    Transfer,
    PartialTransfer,
    Outstanding,
    Obligation,
    Replacement,
    Boundary,
    Resource,
    IdentityExhausted,
    Inconsistent,
}
impl Category {
    pub fn code(&self) -> &'static str {
        use Category::*;
        match self {
            InvalidPlace => "LAB004-E001",
            Storage => "LAB004-E002",
            ConflictingRoot => "LAB004-E003",
            UnknownPlace => "LAB004-E004",
            Component => "LAB004-E005",
            NotVacant => "LAB004-E006",
            Unavailable => "LAB004-E007",
            Incomplete => "LAB004-E008",
            Construction => "LAB004-E009",
            ExpiredConstruction => "LAB004-E010",
            ExpiredValue => "LAB004-E011",
            DuplicateComponent => "LAB004-E012",
            Variant => "LAB004-E013",
            Uninhabited => "LAB004-E014",
            Evidence => "LAB004-E015",
            ByteEvidence => "LAB004-E016",
            Assumption => "LAB004-E017",
            Transfer => "LAB004-E018",
            PartialTransfer => "LAB004-E019",
            Outstanding => "LAB004-E020",
            Obligation => "LAB004-E021",
            Replacement => "LAB004-E022",
            Boundary => "LAB004-E023",
            Resource => "LAB004-E024",
            IdentityExhausted => "LAB004-E025",
            Inconsistent => "LAB004-E026",
        }
    }
}
#[derive(Debug)]
pub enum Cause {
    Pointer(PointerError),
    Representation(AggregateError),
    Primitive(crate::representation::Error),
}
#[derive(Debug)]
pub struct Error {
    pub category: Category,
    pub detail: &'static str,
    pub cause: Option<Box<Cause>>,
}
impl Error {
    pub fn code(&self) -> &'static str {
        self.category.code()
    }
}
impl From<PointerError> for Error {
    fn from(e: PointerError) -> Self {
        Self {
            category: Category::Storage,
            detail: "current provenance",
            cause: Some(Box::new(Cause::Pointer(e))),
        }
    }
}
impl From<AggregateError> for Error {
    fn from(e: AggregateError) -> Self {
        Self {
            category: Category::InvalidPlace,
            detail: "representation",
            cause: Some(Box::new(Cause::Representation(e))),
        }
    }
}
impl From<crate::representation::Error> for Error {
    fn from(e: crate::representation::Error) -> Self {
        Self {
            category: Category::Evidence,
            detail: "primitive validity",
            cause: Some(Box::new(Cause::Primitive(e))),
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;
fn err(category: Category, detail: &'static str) -> Error {
    Error {
        category,
        detail,
        cause: None,
    }
}

#[derive(Clone, Debug)]
struct Token(Rc<()>);
impl PartialEq for Token {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
impl Eq for Token {}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceId {
    token: Token,
    index: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueId {
    place: PlaceId,
    serial: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstructionId {
    place: PlaceId,
    serial: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Vacant,
    Constructing,
    Initialized,
    Partial,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Begin,
    Initialize,
    Commit,
    Fail,
    Destroy,
    Transfer,
    Replace,
    Mutate,
}
#[derive(Clone, Debug)]
pub struct Assumption {
    place: PlaceId,
    revision: u64,
    operation: Operation,
    // Persistent semantic places do not identify their enclosing lifetimes.
    // Snapshot states, not revisions: sibling progress may touch an ancestor
    // without ending the applicable construction or partial occupation.
    enclosing: Vec<(usize, State)>,
}
#[derive(Clone, Debug)]
pub struct RootAssumption {
    token: Token,
    pointer: AbstractPointer,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lifecycle {
    pub resource: bool,
    pub custom_destructor: bool,
    /// Explicitly assumed eligible, no carried dependencies or custom destructor.
    pub partial_transfer: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Vacant,
    Constructing(u64),
    Initialized(u64),
    // Retain the originating occupation identity after a permitted transfer.
    Partial(u64),
}
impl State {
    fn condition(&self) -> Condition {
        match self {
            Self::Vacant => Condition::Vacant,
            Self::Constructing(_) => Condition::Constructing,
            Self::Initialized(_) => Condition::Initialized,
            Self::Partial(_) => Condition::Partial,
        }
    }
}
#[derive(Clone, Debug)]
struct Place {
    analysis: Rc<Analysis>,
    path: Vec<SumQueryStep>,
    pointer: AbstractPointer,
    parent: Option<usize>,
    children: BTreeMap<usize, usize>,
    state: State,
    revision: u64,
    selected: Option<usize>,
    journal: Vec<usize>,
    lifecycle: Lifecycle,
    obligation: Option<usize>,
    raw: Option<crate::representation::validity::RawRepresentation>,
    reservation: Option<u64>,
    sequence: Option<(usize, u64)>,
}
#[derive(Clone, Debug)]
struct Root {
    storage: StorageId,
    start: u128,
    end: u128,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: EventKind,
    pub place: PlaceId,
    pub identity: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Begin,
    Initialize,
    Commit,
    CustomDestroy,
    Destroy,
    Discharge,
    Fail,
    TransferOut,
    TransferIn,
    Reserve,
    Prepared,
    Activate,
    Install,
    Cancel,
    Mutate,
}
#[derive(Clone, Debug)]
struct Obligation {
    owner: usize,
    discharged: bool,
}
#[derive(Clone, Debug, Default)]
struct Data {
    places: Vec<Place>,
    roots: Vec<Root>,
    serial: u64,
    constructions: usize,
    obligations: Vec<Obligation>,
    events: Vec<Event>,
    preparations: Vec<lifecycle::Preparation>,
    sequences: Vec<sequences::Prefix>,
    last_work: usize,
    maximum_work: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub roots: usize,
    pub places: usize,
    pub depth: usize,
    pub constructions: usize,
    pub obligations: usize,
    pub events: usize,
    pub array_elements: usize,
    pub work: usize,
    pub byte_extent: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            roots: 4096,
            places: 16384,
            depth: 64,
            constructions: 4096,
            obligations: 16384,
            events: 65536,
            array_elements: 1024,
            work: 100000,
            byte_extent: 4096,
        }
    }
}
impl Limits {
    fn validate(self) -> Result<Self> {
        let max = Self::default();
        for (v, m) in [
            (self.roots, max.roots),
            (self.places, max.places),
            (self.depth, max.depth),
            (self.constructions, max.constructions),
            (self.obligations, max.obligations),
            (self.events, max.events),
            (self.array_elements, max.array_elements),
            (self.work, max.work),
            (self.byte_extent, max.byte_extent),
        ] {
            if v > m {
                return Err(err(Category::Resource, "invalid configured limit"));
            }
        }
        Ok(self)
    }
}
struct Work {
    remaining: usize,
}
impl Work {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(n)
            .ok_or_else(|| err(Category::Resource, "operation work"))?;
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub storage: usize,
    pub roots: usize,
    pub places: usize,
    pub constructions: usize,
    pub obligations: usize,
    pub outstanding: usize,
    pub events: usize,
    pub maximum_depth: usize,
    pub last_work: usize,
    pub maximum_work: usize,
}
/// Owns the sole storage-liveness authority. No Clone or mutable Universe escape.
pub struct StorageModel<'a, 's> {
    universe: Universe,
    registry: &'a StructRegistry<'s>,
    policy: PlacementPolicy,
    sum_policy: SumPolicy,
    token: Token,
    limits: Limits,
    data: Data,
}
impl<'a, 's> StorageModel<'a, 's> {
    pub fn new(
        registry: &'a StructRegistry<'s>,
        target: Target,
        policy: PlacementPolicy,
        sum_policy: SumPolicy,
        limits: Limits,
    ) -> Result<Self> {
        Ok(Self {
            universe: Universe::new(target, ProvenanceLimits::default())?,
            registry,
            policy,
            sum_policy,
            token: Token(Rc::new(())),
            limits: limits.validate()?,
            data: Data::default(),
        })
    }
    pub fn universe(&self) -> &Universe {
        &self.universe
    }
    pub fn metrics(&self) -> Metrics {
        Metrics {
            storage: self.universe.storage_count(),
            roots: self.data.roots.len(),
            places: self.data.places.len(),
            constructions: self.data.constructions,
            obligations: self.data.obligations.len(),
            outstanding: self
                .data
                .obligations
                .iter()
                .filter(|o| !o.discharged)
                .count(),
            events: self.data.events.len(),
            maximum_depth: self
                .data
                .places
                .iter()
                .map(|p| p.path.len())
                .max()
                .unwrap_or(0),
            last_work: self.data.last_work,
            maximum_work: self.data.maximum_work,
        }
    }
    pub fn events(&self) -> &[Event] {
        &self.data.events
    }
    pub fn byte_evidence(&self, extent: usize) -> Result<super::ByteEvidence> {
        if extent > self.limits.byte_extent {
            return Err(err(Category::Resource, "configured byte fixture extent"));
        }
        super::ByteEvidence::new(extent)
    }
    pub fn establish_storage(
        &mut self,
        base: u64,
        extent: u64,
        alignment: u64,
        origin: Origin,
    ) -> Result<StorageId> {
        Ok(self.universe.establish(base, extent, alignment, origin)?)
    }
    pub fn release_storage(&mut self, id: &StorageId) -> Result<()> {
        let mut w = Work {
            remaining: self.limits.work,
        };
        self.universe.storage_record(id)?;
        for p in &self.data.preparations {
            w.charge(1)?;
            if p.active && [p.temporary,p.destination].iter().any(|&i|matches!(self.data.places[i].pointer.relationship(),Relationship::Storage{id:s,..} if s==id)) {
                return Err(err(Category::Outstanding,"replacement reservation remains"));
            }
        }
        for p in &self.data.places {
            w.charge(1)?;
            if matches!(p.pointer.relationship(),Relationship::Storage{id:s,..} if s==id)
                && !matches!(p.state, State::Vacant)
            {
                return Err(err(
                    Category::Outstanding,
                    "managed value or construction remains",
                ));
            }
        }
        Ok(self.universe.end(id)?)
    }
    /// Trusted root-establishment assertion, deliberately separate from provenance.
    pub fn assume_root(&self, pointer: &AbstractPointer) -> Result<RootAssumption> {
        if pointer.restriction() != Restriction::Mutable {
            return Err(err(Category::Assumption, "restricted root"));
        }
        Ok(RootAssumption {
            token: self.token.clone(),
            pointer: pointer.clone(),
        })
    }
    pub fn establish_root(
        &mut self,
        pointer: &AbstractPointer,
        ty: &Type,
        a: &RootAssumption,
        controlled_zero_sized: bool,
    ) -> Result<PlaceId> {
        if a.token != self.token || &a.pointer != pointer {
            return Err(err(Category::Assumption, "root scope"));
        }
        let analysis = Rc::new(
            Resolver::new(
                self.registry,
                self.universe.target(),
                self.policy,
                AnalysisLimits::default(),
            )?
            .with_sum_policy(self.sum_policy)
            .analyze(ty)?,
        );
        let layout = analysis.root().layout();
        if layout.size() == 0 && !controlled_zero_sized {
            return Err(err(
                Category::InvalidPlace,
                "zero-sized root requires controlled fixture",
            ));
        }
        let storage = match pointer.relationship() {
            Relationship::Storage { id, .. } => id.clone(),
            _ => return Err(err(Category::Storage, "root provenance")),
        };
        self.check_numerical(pointer, layout)?;
        let start = u128::from(pointer.address());
        let end = start + u128::from(layout.size());
        let id = self.edit(|s, d, w| {
            s.check_overlap(d, &storage, start, end, w)?;
            let i = d.places.len();
            d.roots.push(Root {
                storage,
                start,
                end,
            });
            d.places.push(Place {
                analysis,
                path: vec![],
                pointer: pointer.clone(),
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
                sequence: None,
            });
            Ok(s.id(i))
        })?;
        Ok(id)
    }
    fn check_overlap(
        &self,
        d: &Data,
        storage: &StorageId,
        start: u128,
        end: u128,
        w: &mut Work,
    ) -> Result<()> {
        for r in &d.roots {
            w.charge(1)?;
            if &r.storage == storage
                && ((start < end && r.start < r.end && start < r.end && r.start < end)
                    || (start == end && r.start == start && r.end == end))
            {
                return Err(err(Category::ConflictingRoot, "independent roots"));
            }
        }
        Ok(())
    }
    fn check_numerical(&self, p: &AbstractPointer, l: ValidatedLayout) -> Result<()> {
        // Controlled zero-sized roots at live empty storage are the one narrow
        // fixture exception to ordinary provenance ending-boundary access.
        if l.size() == 0 && p.logical_position().is_none() {
            let Relationship::Storage { id, permitted } = p.relationship() else {
                return Err(err(Category::Storage, "zero-sized provenance"));
            };
            let r = self.universe.storage_record(id)?;
            if r.state() != StorageState::Live {
                return Err(err(Category::Storage, "expired storage"));
            }
            if u128::from(p.address()) < permitted.start()
                || u128::from(p.address()) > permitted.end()
                || !p.address().is_multiple_of(l.alignment())
            {
                return Err(err(Category::Storage, "zero-sized range/alignment"));
            }
            Ok(())
        } else {
            self.universe.numerical_prerequisites(p, l)?;
            Ok(())
        }
    }
    fn id(&self, index: usize) -> PlaceId {
        PlaceId {
            token: self.token.clone(),
            index,
        }
    }
    fn index(&self, d: &Data, id: &PlaceId) -> Result<usize> {
        if id.token != self.token || id.index >= d.places.len() {
            return Err(err(Category::UnknownPlace, "model/place identity"));
        }
        let p = &d.places[id.index];
        let q = p.analysis.sum_query(&p.path)?;
        self.check_numerical(&p.pointer, q.layout)?;
        let mut child = p;
        while let Some(parent) = child.parent {
            let owner = &d.places[parent];
            if let Some(SumQueryStep::VariantPosition(v)) = child.path.get(owner.path.len()) {
                if owner.selected != Some(*v) {
                    return Err(err(Category::Variant, "inactive payload place"));
                }
            }
            child = owner;
        }
        Ok(id.index)
    }
    pub fn condition(&self, id: &PlaceId) -> Result<Condition> {
        Ok(self.data.places[self.index(&self.data, id)?]
            .state
            .condition())
    }
    pub fn canonical_type(&self, id: &PlaceId) -> Result<&CanonicalType> {
        let p = &self.data.places[self.index(&self.data, id)?];
        Ok(p.analysis
            .sum_query(&p.path)?
            .node
            .ok_or_else(|| err(Category::Inconsistent, "place node"))?
            .identity())
    }
    /// Explicit trusted authorization boundary; callers assert external obligations.
    /// The token cannot widen its operation/place/revision/enclosing-state scope.
    pub fn assume(&self, id: &PlaceId, operation: Operation) -> Result<Assumption> {
        let i = self.index(&self.data, id)?;
        if self.data.places[i].pointer.restriction() != Restriction::Mutable {
            return Err(err(Category::Assumption, "read restriction"));
        }
        let mut enclosing = Vec::new();
        let mut current = self.data.places[i].parent;
        while let Some(parent) = current {
            if enclosing.len() >= self.limits.depth {
                return Err(err(Category::Resource, "assumption ancestor depth"));
            }
            let p = &self.data.places[parent];
            enclosing.push((parent, p.state.clone()));
            current = p.parent;
        }
        Ok(Assumption {
            place: id.clone(),
            revision: self.data.places[i].revision,
            operation,
            enclosing,
        })
    }
    fn authorize(&self, d: &Data, id: &PlaceId, a: &Assumption, op: Operation) -> Result<usize> {
        let i = self.index(d, id)?;
        if a.place != *id || a.operation != op || a.revision != d.places[i].revision {
            return Err(err(
                Category::Assumption,
                "stale or differently scoped assumption",
            ));
        }
        let mut parent = d.places[i].parent;
        for (expected, state) in &a.enclosing {
            if parent != Some(*expected) || d.places[*expected].state != *state {
                return Err(err(Category::Assumption, "expired enclosing relationship"));
            }
            parent = d.places[*expected].parent;
        }
        if parent.is_some() {
            return Err(err(
                Category::Assumption,
                "different enclosing relationship",
            ));
        }
        let mut current = Some(i);
        while let Some(j) = current {
            if d.places[j].reservation.is_some() {
                return Err(err(Category::Replacement, "destination reserved"));
            }
            if d.preparations.iter().any(|p| p.active && p.temporary == j)
                && matches!(
                    op,
                    Operation::Destroy
                        | Operation::Transfer
                        | Operation::Replace
                        | Operation::Mutate
                )
            {
                return Err(err(Category::Replacement, "pending replacement owner"));
            }
            current = d.places[j].parent;
        }
        Ok(i)
    }
    fn edit<T>(&mut self, f: impl FnOnce(&Self, &mut Data, &mut Work) -> Result<T>) -> Result<T> {
        let mut w = Work {
            remaining: self.limits.work,
        };
        self.charge_snapshot(&mut w)?;
        let mut candidate = self.data.clone();
        let output = f(self, &mut candidate, &mut w)?;
        self.capacity(&candidate)?;
        candidate.last_work = self.limits.work - w.remaining;
        candidate.maximum_work = candidate.maximum_work.max(candidate.last_work);
        self.data = candidate;
        Ok(output)
    }
    fn charge_snapshot(&self, w: &mut Work) -> Result<()> {
        w.charge(
            self.data.places.len()
                + self.data.obligations.len()
                + self.data.events.len()
                + self.data.roots.len()
                + self.data.preparations.len()
                + self.data.sequences.len()
                + 1,
        )?;
        for p in &self.data.places {
            w.charge(p.path.len() + p.children.len() + p.journal.len())?;
        }
        for seq in &self.data.sequences {
            w.charge(seq.retained_places())?;
        }
        Ok(())
    }
    fn capacity(&self, d: &Data) -> Result<()> {
        for (n, max) in [
            (d.roots.len(), self.limits.roots),
            (d.places.len(), self.limits.places),
            (d.constructions, self.limits.constructions),
            (d.obligations.len(), self.limits.obligations),
            (d.events.len(), self.limits.events),
        ] {
            if n > max {
                return Err(err(Category::Resource, "retained metadata"));
            }
        }
        Ok(())
    }
}
