#![allow(dead_code)]
use cernic_lab::representation::{
    aggregate::*,
    layout::{Layout, ValidatedLayout},
    provenance::*,
    target::*,
};
use cernic_lab::{PointerKind::*, Primitive::*, *};
pub fn target() -> Target {
    TargetConfig::lab_le64().validate().unwrap()
}
pub fn universe() -> Universe {
    Universe::new(target(), ProvenanceLimits::default()).unwrap()
}
pub fn layout(size: u64, alignment: u64) -> ValidatedLayout {
    ValidatedLayout::try_from(Layout { size, alignment }).unwrap()
}
pub fn pointer(kind: PointerKind, t: Type) -> Type {
    Type::Pointer {
        kind,
        referent: Box::new(t),
    }
}
pub fn nominal(id: &str, args: Vec<Type>) -> Type {
    Type::Nominal(id.into(), args.into_iter().map(Argument::Type).collect())
}
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}
#[derive(Default)]
pub struct Counts {
    pub success: u64,
    pub rejected: u64,
}
impl Counts {
    pub fn observe(&mut self, success: bool) {
        if success {
            self.success += 1
        } else {
            self.rejected += 1
        }
    }
    pub fn report(&self, domain: &str, seed: u64) {
        println!("LAB00705_STATS {{\"domain\":\"{domain}\",\"seed\":{seed},\"cases\":{},\"success\":{},\"expected_rejection\":{}}}",self.success+self.rejected,self.success,self.rejected);
    }
    pub fn mixed(&self) {
        let n = self.success + self.rejected;
        assert!(self.success >= n / 10 && self.rejected >= n / 10);
    }
}
#[derive(Default)]
pub struct HistoryStats {
    pub histories: u64,
    pub operations: u64,
    pub success: u64,
    pub rejected: u64,
    pub reuse: u64,
    pub expired: u64,
    pub cross: u64,
    pub invariants: u64,
    pub all_success: u64,
    pub harness_rejections: u64,
    pub transition_api_calls: u64,
}
impl HistoryStats {
    pub fn report(&self, domain: &str, seed: u64) {
        println!("LAB00705_HISTORY {{\"domain\":\"{domain}\",\"seed\":{seed},\"histories\":{},\"operations\":{},\"successful_transitions\":{},\"expected_rejected_transitions\":{},\"reuse_events\":{},\"expired_checks\":{},\"cross_universe_rejections\":{},\"final_invariant_checks\":{},\"all_success_histories\":{},\"histories_with_rejection\":{},\"harness_rejections\":{}}}",self.histories,self.operations,self.success,self.rejected,self.reuse,self.expired,self.cross,self.invariants,self.all_success,self.histories-self.all_success,self.harness_rejections);
        println!(
            "LAB00705_HISTORY_APIS {{\"domain\":\"{domain}\",\"transition_api_calls\":{}}}",
            self.transition_api_calls
        );
    }
}
// Independent, deliberately small reference machine. No production handles,
// provenance helpers, arithmetic helpers or prerequisite queries.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct Reference {
    ever: [bool; 2],
    live: [bool; 2],
    retained: Option<usize>,
}
impl Reference {
    fn step(&mut self, op: u8) -> bool {
        match op {
            0 | 2 => {
                let i = usize::from(op == 2);
                if self.ever[i] || self.live[1 - i] {
                    return false;
                }
                self.ever[i] = true;
                self.live[i] = true;
                self.retained = Some(i);
                true
            }
            1 | 7 => {
                let i = usize::from(op == 7);
                if !self.live[i] {
                    return false;
                }
                self.live[i] = false;
                true
            }
            3 | 4 => {
                let i = usize::from(op == 4);
                if !self.live[i] {
                    return false;
                }
                self.retained = Some(i);
                true
            }
            5 => self.retained.is_some_and(|i| self.live[i]),
            6 | 8 => false, // cross-universe termination / address-only access
            _ => panic!("unknown reference operation"),
        }
    }
}
pub fn history(ops: &[u8], stats: &mut HistoryStats) {
    let mut u = universe();
    let mut oracle = Reference::default();
    let mut ids: [Option<StorageId>; 2] = [None, None];
    let mut roots: [Option<AbstractPointer>; 2] = [None, None];
    let mut retained: Option<AbstractPointer> = None;
    let mut foreign = universe();
    let fid = foreign.establish(64, 16, 8, Origin::Internal).unwrap();
    let mut any_reject = false;
    for &op in ops {
        stats.operations += 1;
        let old = oracle.clone();
        let expected = oracle.step(op);
        let before_count = u.storage_count();
        let before_retained = retained.clone();
        let mut harness = false;
        let actual = match op {
            0 | 2 => {
                let i = usize::from(op == 2);
                if ids[i].is_some() {
                    harness = true;
                    false
                } else {
                    match u.establish(64, 16, 8, Origin::Internal) {
                        Ok(id) => {
                            let p = u
                                .pointer(&id, 64, RawMutable, Restriction::Mutable)
                                .unwrap();
                            ids[i] = Some(id);
                            roots[i] = Some(p.clone());
                            retained = Some(p);
                            if old.ever[1 - i] {
                                stats.reuse += 1;
                            }
                            true
                        }
                        Err(e) => {
                            assert_eq!(e.code(), "LAB007-E050");
                            false
                        }
                    }
                }
            }
            1 | 7 => {
                let i = usize::from(op == 7);
                if let Some(id) = &ids[i] {
                    match u.end(id) {
                        Ok(()) => true,
                        Err(e) => {
                            assert_eq!(e.code(), "LAB007-E053");
                            stats.expired += 1;
                            false
                        }
                    }
                } else {
                    harness = true;
                    false
                }
            }
            3 | 4 => {
                let i = usize::from(op == 4);
                if let Some(p) = &roots[i] {
                    match u.derive(p, Range::new(64, 72).unwrap(), 64, Restriction::Read) {
                        Ok(q) => {
                            if let Relationship::Storage { permitted, .. } = q.relationship() {
                                assert_eq!((permitted.start(), permitted.end()), (64, 72));
                            }
                            retained = Some(q);
                            true
                        }
                        Err(e) => {
                            assert_eq!(e.code(), "LAB007-E053");
                            stats.expired += 1;
                            false
                        }
                    }
                } else {
                    harness = true;
                    false
                }
            }
            5 => {
                if let Some(p) = &retained {
                    match u.numerical_prerequisites(p, layout(1, 1)) {
                        Ok(e) => {
                            assert!(e.unverified_obligations().contains(&"read authorization"));
                            true
                        }
                        Err(e) => {
                            assert_eq!(e.code(), "LAB007-E053");
                            stats.expired += 1;
                            false
                        }
                    }
                } else {
                    harness = true;
                    false
                }
            }
            6 => {
                assert_eq!(u.end(&fid).unwrap_err().code(), "LAB007-E052");
                stats.cross += 1;
                false
            }
            8 => {
                let p = u.address_only(64, RawRead).unwrap();
                assert_eq!(
                    u.numerical_prerequisites(&p, layout(1, 1))
                        .unwrap_err()
                        .code(),
                    "LAB007-E054"
                );
                false
            }
            _ => panic!(),
        };
        assert_eq!(
            actual, expected,
            "history {ops:?}, operation {op}, reference {old:?}"
        );
        if actual {
            stats.success += 1;
        } else {
            stats.rejected += 1;
            any_reject = true;
            assert_eq!(u.storage_count(), before_count);
            assert_eq!(retained, before_retained);
            assert_eq!(oracle, old);
        }
        stats.harness_rejections += u64::from(harness);
        // Primary Universe calls within commands, excluding setup and read-only
        // invariant observations. Successful establishment also constructs a
        // pointer; address-only inspection performs two calls.
        stats.transition_api_calls +=
            u64::from(!harness) + u64::from(actual && matches!(op, 0 | 2)) + u64::from(op == 8);
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(id.is_some(), oracle.ever[i]);
            if let Some(id) = id {
                assert_eq!(
                    u.storage_record(id).unwrap().state() == StorageState::Live,
                    oracle.live[i]
                );
            }
        }
        if let (Some(a), Some(b)) = (&ids[0], &ids[1]) {
            assert_ne!(a, b);
        }
        if let Some(p) = &retained {
            let Relationship::Storage { id, .. } = p.relationship() else {
                panic!()
            };
            assert_eq!(Some(id), ids[oracle.retained.unwrap()].as_ref());
        }
        if op == 1 || op == 7 {
            assert_eq!(retained, before_retained);
        }
    }
    stats.histories += 1;
    stats.invariants += 1;
    stats.all_success += u64::from(!any_reject);
}
pub fn context() -> Context {
    let mut c = Context::default();
    for (name, params) in [
        ("Opt", 1),
        ("Rev", 1),
        ("Three", 1),
        ("One", 1),
        ("Generic", 1),
        ("Node", 0),
        ("Bad", 0),
        ("Mutual", 0),
        ("Mixed", 0),
    ] {
        c.declare(
            name.into(),
            Declaration::Nominal {
                parameters: vec![Parameter::Type; params],
            },
        )
        .unwrap();
    }
    c.declare("Byte".into(), Declaration::Alias(Type::Primitive(U8)))
        .unwrap();
    c
}
pub fn registry(c: &Context) -> StructRegistry<'_> {
    let mut r = StructRegistry::new(c);
    for n in ["Opt", "Rev", "Three", "One"] {
        let none = VariantDefinition {
            name: "None".into(),
            payload: VariantPayload::Empty,
        };
        let some = VariantDefinition {
            name: "Some".into(),
            payload: VariantPayload::Positional(vec![FieldTypeExpr::TypeParameter(0)]),
        };
        let vs = match n {
            "Rev" => vec![some, none],
            "Three" => vec![
                none,
                some,
                VariantDefinition {
                    name: "Third".into(),
                    payload: VariantPayload::Empty,
                },
            ],
            "One" => vec![some],
            _ => vec![none, some],
        };
        r.insert_enum(EnumDefinition {
            declaration: n.into(),
            variants: vs,
        })
        .unwrap();
    }
    for (name, fields) in [
        (
            "Generic",
            vec![FieldDefinition {
                name: "ptr".into(),
                ty: FieldTypeExpr::Pointer {
                    kind: RawRead,
                    referent: Box::new(FieldTypeExpr::TypeParameter(0)),
                },
            }],
        ),
        (
            "Node",
            vec![FieldDefinition {
                name: "next".into(),
                ty: FieldTypeExpr::Concrete(pointer(RawRead, nominal("Node", vec![]))),
            }],
        ),
        (
            "Bad",
            vec![FieldDefinition {
                name: "next".into(),
                ty: FieldTypeExpr::Concrete(nominal("Bad", vec![])),
            }],
        ),
        (
            "Mutual",
            vec![FieldDefinition {
                name: "next".into(),
                ty: FieldTypeExpr::Concrete(pointer(RawMutable, nominal("Mixed", vec![]))),
            }],
        ),
        (
            "Mixed",
            vec![FieldDefinition {
                name: "next".into(),
                ty: FieldTypeExpr::Concrete(nominal("Mutual", vec![])),
            }],
        ),
    ] {
        r.insert(StructDefinition {
            declaration: name.into(),
            fields,
        })
        .unwrap();
    }
    r
}
pub fn resolver<'a, 's>(
    r: &'a StructRegistry<'s>,
    t: &'a Target,
    p: SumPolicy,
) -> Resolver<'a, 's> {
    Resolver::new(
        r,
        t,
        PlacementPolicy::DeclarationOrder,
        AnalysisLimits::default(),
    )
    .unwrap()
    .with_sum_policy(p)
}
