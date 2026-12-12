use crate::support004::*;
use cernic_lab::{initialization::Error, DeclId, Declaration};
use std::collections::BTreeMap;
// xorshift64: shifts 13,7,17; no ambient randomness or host-dependent seed.
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}
pub(crate) struct Stats {
    domain: &'static str,
    seed: u64,
    cases: u64,
    success: u64,
    rejected: u64,
    checks: u64,
    diagnostics: BTreeMap<&'static str, u64>,
}
impl Stats {
    pub(crate) fn new(domain: &'static str, seed: u64) -> Self {
        Self {
            domain,
            seed,
            cases: 0,
            success: 0,
            rejected: 0,
            checks: 0,
            diagnostics: BTreeMap::new(),
        }
    }
    pub(crate) fn record<T>(&mut self, result: &std::result::Result<T, Error>, expected: bool) {
        self.cases += 1;
        assert_eq!(
            result.is_ok(),
            expected,
            "{} case {}",
            self.domain,
            self.cases
        );
        match result {
            Ok(_) => self.success += 1,
            Err(e) => {
                self.rejected += 1;
                *self.diagnostics.entry(e.code()).or_default() += 1;
            }
        }
    }
    pub(crate) fn check(&mut self, m: &StorageModel<'_, '_>) {
        m.check_invariants().unwrap();
        self.checks += 1;
    }
    pub(crate) fn print(&self, n: u64) {
        assert_eq!(self.cases, n);
        assert!(self.success >= n / 10 && self.rejected >= n / 10);
        let diagnostics = self
            .diagnostics
            .iter()
            .map(|(k, v)| format!("\"{k}\":{v}"))
            .collect::<Vec<_>>()
            .join(",");
        println!("LAB004_STATS {{\"domain\":\"{}\",\"seed\":{},\"cases\":{},\"success\":{},\"rejected\":{},\"invariant_checks\":{},\"diagnostics\":{{{diagnostics}}}}}",self.domain,self.seed,self.cases,self.success,self.rejected,self.checks);
    }
}
#[test]
fn generated_roots_10000() {
    let seed = 0x4001;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_roots", seed);
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for _ in 0..10000 {
        let good = rng.next() & 1 == 0;
        let offset = if good {
            4 * (rng.next() % 8)
        } else {
            1 + 4 * (rng.next() % 8)
        };
        let mut m = model(&r);
        let id = m.establish_storage(4096, 64, 8, Origin::Internal).unwrap();
        let p = m
            .universe()
            .pointer(
                &id,
                4096 + offset,
                PointerKind::RawMutable,
                Restriction::Mutable,
            )
            .unwrap();
        let before = m.metrics();
        let result = m.establish_root(&p, &scalar(), &m.assume_root(&p).unwrap(), false);
        stats.record(&result, good);
        if !good {
            assert_eq!(m.metrics(), before);
        }
        stats.check(&m);
    }
    stats.print(10000);
}
#[test]
fn generated_nested_15000() {
    let seed = 0x4002;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_nested", seed);
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for _ in 0..15000 {
        let good = rng.next() & 1 == 0;
        let depth = 1 + (rng.next() % 5) as usize;
        let mut ty = scalar();
        for _ in 0..depth {
            ty = Type::Tuple(vec![scalar(), ty]);
        }
        let mut m = model(&r);
        let (p, _) = root(&mut m, &ty);
        let mut parents = vec![];
        let mut current = p.clone();
        for _ in 0..depth {
            let con = begin(&mut m, &current, None);
            let first = m.component(&current, 0).unwrap();
            initialize(&mut m, &first, true);
            let next = m.component(&current, 1).unwrap();
            parents.push((current, con));
            current = next;
        }
        if good {
            initialize(&mut m, &current, true);
        }
        for (p, c) in parents.iter().skip(1).rev() {
            let result = m.commit(
                c,
                &m.assume(p, Operation::Commit).unwrap(),
                "nested complete invariant",
            );
            assert_eq!(result.is_ok(), good);
        }
        let result = m.commit(
            &parents[0].1,
            &m.assume(&p, Operation::Commit).unwrap(),
            "outer invariant",
        );
        stats.record(&result, good);
        if let Ok(v) = result {
            destroy(&mut m, &p, &v);
        } else {
            m.fail(&parents[0].1, &m.assume(&p, Operation::Fail).unwrap())
                .unwrap();
        }
        assert_eq!(m.metrics().outstanding, 0);
        stats.check(&m);
    }
    stats.print(15000);
}
#[test]
fn generated_construction_failure_20000() {
    let seed = 0x4003;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_construction_failure", seed);
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for _ in 0..20000 {
        let good = rng.next() & 1 == 0;
        let n = 1 + (rng.next() % 8) as usize;
        let stop = (rng.next() % n as u64) as usize;
        let mut order: Vec<_> = (0..n).collect();
        for i in (1..n).rev() {
            order.swap(i, (rng.next() % (i + 1) as u64) as usize);
        }
        let mut m = model(&r);
        let (p, _) = root(&mut m, &Type::Tuple(vec![scalar(); n]));
        let con = begin(&mut m, &p, None);
        let mut expected = vec![];
        for &i in &order[..stop] {
            let ch = m.component(&p, i).unwrap();
            initialize(&mut m, &ch, true);
            expected.insert(0, ch);
        }
        let start = m.events().len();
        let result = if good {
            m.fail(&con, &m.assume(&p, Operation::Fail).unwrap())
        } else {
            m.commit(
                &con,
                &m.assume(&p, Operation::Commit).unwrap(),
                "incomplete",
            )
            .map(|_| ())
        };
        stats.record(&result, good);
        if !good {
            m.fail(&con, &m.assume(&p, Operation::Fail).unwrap())
                .unwrap();
        }
        let actual: Vec<_> = m.events()[start..]
            .iter()
            .filter(|e| e.kind == EventKind::Destroy)
            .map(|e| e.place.clone())
            .collect();
        assert_eq!(actual, expected);
        stats.check(&m);
    }
    stats.print(20000);
}
#[test]
fn generated_sequences_20000() {
    let seed = 0x4004;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_sequences", seed);
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for _ in 0..20000 {
        let good = rng.next() & 1 == 0;
        let capacity = 1 + rng.next() % 16;
        let len = 1 + rng.next() % capacity;
        let pos = if good {
            rng.next() % len
        } else {
            len + rng.next() % (capacity - len + 1)
        };
        let mut m = model(&r);
        let id = m.establish_storage(4096, 128, 8, Origin::Internal).unwrap();
        let ptr = m
            .universe()
            .pointer(&id, 4096, PointerKind::RawMutable, Restriction::Mutable)
            .unwrap();
        let seq = m
            .establish_prefix(&ptr, &scalar(), capacity, &m.assume_root(&ptr).unwrap())
            .unwrap();
        for _ in 0..len {
            m.append(
                &seq,
                &m.assume_sequence(&seq, SequenceOperation::Append).unwrap(),
                Evidence::Trusted("uniform valid scalar"),
                Lifecycle::default(),
            )
            .unwrap();
        }
        let result = m.prefix_value(&seq, pos);
        stats.record(&result, good);
        m.cleanup_prefix(
            &seq,
            &m.assume_sequence(&seq, SequenceOperation::Cleanup).unwrap(),
        )
        .unwrap();
        stats.check(&m);
    }
    stats.print(20000);
}
#[test]
fn generated_mixed_variant_payloads_15000() {
    let seed = 0x4005;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_variants", seed);
    for _ in 0..15000 {
        let good = rng.next() & 1 == 0;
        let selected = (rng.next() % 3) as usize;
        let counts = [
            1 + (rng.next() % 4) as usize,
            1 + (rng.next() % 4) as usize,
            1 + (rng.next() % 4) as usize,
        ];
        let mut c = Context::default();
        let id = DeclId::from("Mixed");
        c.declare(id.clone(), Declaration::Nominal { parameters: vec![] })
            .unwrap();
        let mut r = StructRegistry::new(&c);
        r.insert_enum(EnumDefinition {
            declaration: id.clone(),
            variants: counts
                .iter()
                .enumerate()
                .map(|(i, &n)| VariantDefinition {
                    name: format!("V{i}"),
                    payload: VariantPayload::Positional(
                        (0..n)
                            .map(|j| {
                                FieldTypeExpr::Concrete(if j % 2 == 0 {
                                    scalar()
                                } else {
                                    Type::Primitive(Primitive::Unit)
                                })
                            })
                            .collect(),
                    ),
                })
                .collect(),
        })
        .unwrap();
        let mut m = model(&r);
        let (p, _) = root(&mut m, &Type::Nominal(id, vec![]));
        let con = begin(&mut m, &p, Some(selected));
        for i in 0..(counts[selected] - usize::from(!good)) {
            let ch = m.component(&p, i).unwrap();
            initialize(&mut m, &ch, true);
        }
        let result = m.commit(
            &con,
            &m.assume(&p, Operation::Commit).unwrap(),
            "variant invariant",
        );
        stats.record(&result, good);
        if let Ok(v) = result {
            destroy(&mut m, &p, &v);
        } else {
            m.fail(&con, &m.assume(&p, Operation::Fail).unwrap())
                .unwrap();
        }
        stats.check(&m);
    }
    stats.print(15000);
}
#[test]
fn generated_validity_bytes_10000() {
    use cernic_lab::representation::encoding::ByteOrder;
    let seed = 0x4006;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_validity_bytes", seed);
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for _ in 0..10000 {
        let good = rng.next() & 1 == 0;
        let mode = rng.next() % 3;
        let mut m = model(&r);
        let primitive = if mode == 0 {
            Primitive::Bool
        } else {
            Primitive::Char
        };
        let (p, _) = root(&mut m, &Type::Primitive(primitive));
        let mut bytes = ByteEvidence::new(if mode == 0 { 1 } else { 4 }).unwrap();
        if mode == 0 {
            bytes
                .write(
                    0,
                    &[if good {
                        (rng.next() % 2) as u8
                    } else {
                        2 + (rng.next() % 254) as u8
                    }],
                )
                .unwrap();
        } else {
            let bits = if good {
                0x10000 + (rng.next() % 0x100000) as u32
            } else if mode == 1 {
                0xd800 + (rng.next() % 0x800) as u32
            } else {
                0x110000 + (rng.next() % 0x1000) as u32
            };
            bytes.write(0, &bits.to_be_bytes()).unwrap();
        }
        let result = bytes
            .primitive(
                m.canonical_type(&p).unwrap(),
                m.universe().target(),
                ByteOrder::Big,
            )
            .and_then(|e| {
                m.initialize(
                    &p,
                    &m.assume(&p, Operation::Initialize).unwrap(),
                    e,
                    Lifecycle::default(),
                )
            });
        stats.record(&result, good);
        assert_eq!(
            m.condition(&p).unwrap(),
            if good {
                Condition::Initialized
            } else {
                Condition::Vacant
            }
        );
        stats.check(&m);
    }
    stats.print(10000);
}
#[test]
fn generated_value_lifetimes_20000() {
    let seed = 0x4007;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_value_lifetimes", seed);
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for _ in 0..20000 {
        let good = rng.next() & 1 == 0;
        let mut m = model(&r);
        let (p, _) = root(&mut m, &scalar());
        let old = initialize(&mut m, &p, true);
        destroy(&mut m, &p, &old);
        let current = initialize(&mut m, &p, true);
        for _ in 0..rng.next() % 4 {
            m.mutate(
                &current,
                &m.assume(&p, Operation::Mutate).unwrap(),
                RawRepresentation::Bits(rng.next() & 0xffffffff),
            )
            .unwrap();
        }
        let result = m.validate_value(if good { &current } else { &old });
        stats.record(&result, good);
        assert_ne!(old, current);
        stats.check(&m);
    }
    stats.print(20000);
}
#[test]
fn generated_transfer_destroy_replace_20000() {
    let seed = 0x4008;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_lifecycle", seed);
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for _ in 0..20000 {
        let good = rng.next() & 1 == 0;
        let mode = rng.next() % 3;
        let mut m = model(&r);
        let (p, _) = root(&mut m, &scalar());
        let (t, _) = root(&mut m, &scalar());
        let v = initialize(&mut m, &p, true);
        let result = match mode {
            0 => {
                if !good {
                    initialize(&mut m, &t, true);
                }
                m.transfer(
                    &v,
                    &t,
                    &m.assume(&p, Operation::Transfer).unwrap(),
                    &m.assume(&t, Operation::Transfer).unwrap(),
                )
                .map(|_| ())
            }
            1 => {
                let prep = m
                    .reserve_replacement(&v, &t, &m.assume(&p, Operation::Replace).unwrap())
                    .unwrap();
                if good {
                    initialize(&mut m, &t, true);
                }
                let result = m.commit_replacement(&prep).map(|_| ());
                if !good {
                    m.fail_replacement(&prep).unwrap();
                }
                result
            }
            _ => {
                if !good {
                    destroy(&mut m, &p, &v);
                }
                m.destroy(&v, &m.assume(&p, Operation::Destroy).unwrap())
            }
        };
        stats.record(&result, good);
        stats.check(&m);
    }
    stats.print(20000);
}
#[test]
fn generated_release_obligations_10000() {
    let seed = 0x4009;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_release", seed);
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for _ in 0..10000 {
        let good = rng.next() & 1 == 0;
        let mut m = model(&r);
        let (p, id) = root(&mut m, &scalar());
        let v = initialize(&mut m, &p, true);
        if good {
            destroy(&mut m, &p, &v);
        }
        let before = m.metrics();
        let result = m.release_storage(&id);
        stats.record(&result, good);
        if !good {
            assert_eq!(m.metrics(), before);
            m.validate_value(&v).unwrap();
            destroy(&mut m, &p, &v);
            m.release_storage(&id).unwrap();
        }
        assert!(m.validate_value(&v).is_err());
        assert_eq!(m.metrics().outstanding, 0);
        stats.check(&m);
    }
    stats.print(10000);
}
