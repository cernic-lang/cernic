use crate::{
    generated::{Rng, Stats},
    support004::*,
};
use cernic_lab::{DeclId, Declaration};
use std::collections::BTreeMap;
#[test]
fn generated_combined_transition_histories_20000() {
    let seed = 0x400a;
    let mut rng = Rng(seed);
    let mut stats = Stats::new("generated_combined", seed);
    let mut c = Context::default();
    let enum_id = DeclId::from("Optional");
    c.declare(enum_id.clone(), Declaration::Nominal { parameters: vec![] })
        .unwrap();
    let mut r = StructRegistry::new(&c);
    r.insert_enum(EnumDefinition {
        declaration: enum_id.clone(),
        variants: vec![
            VariantDefinition {
                name: "None".into(),
                payload: VariantPayload::Empty,
            },
            VariantDefinition {
                name: "Some".into(),
                payload: VariantPayload::Positional(vec![FieldTypeExpr::Concrete(
                    Type::Primitive(Primitive::Bool),
                )]),
            },
        ],
    })
    .unwrap();
    let mut operations: BTreeMap<&str, u64> = BTreeMap::new();
    let mut diagnostics: BTreeMap<&str, u64> = BTreeMap::new();
    let mut commands = 0;
    let mut success = 0;
    let mut rejected = 0;
    let mut checks = 0;
    let mut established = 0;
    let mut discharged = 0;
    for _ in 0..20000 {
        let good = rng.next() & 1 == 0;
        let replace = rng.next() & 1 == 0;
        let capacity = 1 + rng.next() % 4;
        let policy = if rng.next() & 1 == 0 {
            SumPolicy::Explicit
        } else {
            SumPolicy::NicheAware
        };
        let mut m = StorageModel::new(
            &r,
            TargetConfig::lab_le64().validate().unwrap(),
            PlacementPolicy::AlignmentDescending,
            policy,
            Limits::default(),
        )
        .unwrap();
        let mut debt = 0i64;
        // Scripted histories have an independently specified order. Every
        // primary command, including rejects, checks state and debt conservation.
        macro_rules! step {
            ($name:literal,$call:expr,$ok:expr,$delta:expr) => {{
                let before = m.metrics();
                let result = $call;
                commands += 1;
                *operations.entry($name).or_default() += 1;
                assert_eq!(result.is_ok(), $ok, "{}", $name);
                if result.is_ok() {
                    let delta: i64 = $delta;
                    success += 1;
                    debt += delta;
                    if delta > 0 {
                        established += delta as u64;
                    } else {
                        discharged += (-delta) as u64;
                    }
                } else {
                    rejected += 1;
                    assert_eq!(before, m.metrics());
                    *diagnostics
                        .entry(result.as_ref().err().unwrap().code())
                        .or_default() += 1;
                }
                assert_eq!(m.metrics().outstanding as i64, debt);
                m.check_invariants().unwrap();
                checks += 1;
                result
            }};
        }
        let storage = step!(
            "establish_storage",
            m.establish_storage(4096, 256, 8, Origin::Internal),
            true,
            0
        )
        .unwrap();
        let pointer = m
            .universe()
            .pointer(
                &storage,
                4096,
                PointerKind::RawMutable,
                Restriction::Mutable,
            )
            .unwrap();
        let ty = Type::Tuple(vec![scalar(), Type::Tuple(vec![scalar(), scalar()])]);
        let p = step!(
            "establish_root",
            m.establish_root(&pointer, &ty, &m.assume_root(&pointer).unwrap(), false),
            true,
            0
        )
        .unwrap();
        step!(
            "overlapping_root",
            m.establish_root(
                &pointer,
                &scalar(),
                &m.assume_root(&pointer).unwrap(),
                false
            ),
            false,
            0
        )
        .unwrap_err();
        let con = step!(
            "begin_nested",
            m.begin(
                &p,
                &m.assume(&p, Operation::Begin).unwrap(),
                None,
                Lifecycle::default()
            ),
            true,
            0
        )
        .unwrap();
        let first = step!("component", m.component(&p, 0), true, 0).unwrap();
        step!(
            "initialize_component",
            m.initialize(
                &first,
                &m.assume(&first, Operation::Initialize).unwrap(),
                Evidence::Trusted("valid scalar resource"),
                Lifecycle {
                    resource: true,
                    ..Lifecycle::default()
                }
            ),
            true,
            1
        )
        .unwrap();
        let inner = step!("component", m.component(&p, 1), true, 0).unwrap();
        step!(
            "begin_nested",
            m.begin(
                &inner,
                &m.assume(&inner, Operation::Begin).unwrap(),
                None,
                Lifecycle::default()
            ),
            true,
            0
        )
        .unwrap();
        let child = step!("component", m.component(&inner, 0), true, 0).unwrap();
        step!(
            "initialize_component",
            m.initialize(
                &child,
                &m.assume(&child, Operation::Initialize).unwrap(),
                Evidence::Trusted("valid scalar resource"),
                Lifecycle {
                    resource: true,
                    ..Lifecycle::default()
                }
            ),
            true,
            1
        )
        .unwrap();
        step!(
            "reject_incomplete_commit",
            m.commit(
                &con,
                &m.assume(&p, Operation::Commit).unwrap(),
                "incomplete"
            ),
            false,
            0
        )
        .unwrap_err();
        step!(
            "recoverable_failure",
            m.fail(&con, &m.assume(&p, Operation::Fail).unwrap()),
            true,
            -2
        )
        .unwrap();
        step!(
            "stale_construction",
            m.fail(&con, &m.assume(&p, Operation::Fail).unwrap()),
            false,
            0
        )
        .unwrap_err();
        step!("release_storage", m.release_storage(&storage), true, 0).unwrap();
        step!("stale_place", m.condition(&p), false, 0).unwrap_err();
        let second = step!(
            "address_reuse",
            m.establish_storage(4096, 256, 8, Origin::Internal),
            true,
            0
        )
        .unwrap();
        assert_ne!(storage, second);
        let pointer = m
            .universe()
            .pointer(&second, 4096, PointerKind::RawMutable, Restriction::Mutable)
            .unwrap();
        let p = step!(
            "establish_root",
            m.establish_root(
                &pointer,
                &scalar(),
                &m.assume_root(&pointer).unwrap(),
                false
            ),
            true,
            0
        )
        .unwrap();
        let foreign = model(&r);
        step!("cross_model_place", foreign.condition(&p), false, 0).unwrap_err();
        let (dest, _) = root(&mut m, &scalar());
        let (temp, _) = root(&mut m, &scalar());
        let old = step!(
            "initialize",
            m.initialize(
                &p,
                &m.assume(&p, Operation::Initialize).unwrap(),
                Evidence::Trusted("valid resource"),
                Lifecycle {
                    resource: true,
                    ..Lifecycle::default()
                }
            ),
            true,
            1
        )
        .unwrap();
        let transferred = step!(
            "transfer",
            m.transfer(
                &old,
                &dest,
                &m.assume(&p, Operation::Transfer).unwrap(),
                &m.assume(&dest, Operation::Transfer).unwrap()
            ),
            true,
            0
        )
        .unwrap();
        step!(
            "stale_value",
            m.destroy(&old, &m.assume(&p, Operation::Destroy).unwrap()),
            false,
            0
        )
        .unwrap_err();
        let prep = step!(
            "reserve",
            m.reserve_replacement(
                &transferred,
                &temp,
                &m.assume(&dest, Operation::Replace).unwrap()
            ),
            true,
            0
        )
        .unwrap();
        step!(
            "reserved_mutation",
            m.mutate(
                &transferred,
                &m.assume(&dest, Operation::Mutate).unwrap(),
                RawRepresentation::Bits(2)
            ),
            false,
            0
        )
        .unwrap_err();
        step!(
            "prepare",
            m.initialize(
                &temp,
                &m.assume(&temp, Operation::Initialize).unwrap(),
                Evidence::Trusted("valid replacement"),
                Lifecycle {
                    resource: true,
                    ..Lifecycle::default()
                }
            ),
            true,
            1
        )
        .unwrap();
        let current = if replace {
            step!("commit_replacement", m.commit_replacement(&prep), true, -1).unwrap()
        } else {
            step!("fail_replacement", m.fail_replacement(&prep), true, -1).unwrap();
            transferred
        };
        step!(
            "mutate",
            m.mutate(
                &current,
                &m.assume(&dest, Operation::Mutate).unwrap(),
                RawRepresentation::Bits(rng.next() & 0xffffffff)
            ),
            true,
            0
        )
        .unwrap();
        let st = step!(
            "establish_storage",
            m.establish_storage(0x90000, 0, 1, Origin::Internal),
            true,
            0
        )
        .unwrap();
        let ptr = m
            .universe()
            .pointer(&st, 0x90000, PointerKind::RawMutable, Restriction::Mutable)
            .unwrap();
        let seq = step!(
            "establish_prefix",
            m.establish_prefix(
                &ptr,
                &Type::Primitive(Primitive::Unit),
                capacity,
                &m.assume_root(&ptr).unwrap()
            ),
            true,
            0
        )
        .unwrap();
        let first = step!(
            "append",
            m.append(
                &seq,
                &m.assume_sequence(&seq, SequenceOperation::Append).unwrap(),
                Evidence::Primitive(RawRepresentation::Empty),
                Lifecycle {
                    resource: true,
                    ..Lifecycle::default()
                }
            ),
            true,
            1
        )
        .unwrap();
        step!("reserved_element", m.prefix_value(&seq, capacity), false, 0).unwrap_err();
        step!(
            "pop",
            m.pop(
                &seq,
                &m.assume_sequence(&seq, SequenceOperation::Pop).unwrap()
            ),
            true,
            -1
        )
        .unwrap();
        let next = step!(
            "append",
            m.append(
                &seq,
                &m.assume_sequence(&seq, SequenceOperation::Append).unwrap(),
                Evidence::Primitive(RawRepresentation::Empty),
                Lifecycle {
                    resource: true,
                    ..Lifecycle::default()
                }
            ),
            true,
            1
        )
        .unwrap();
        assert_ne!(first, next);
        step!("release_with_resource", m.release_storage(&st), false, 0).unwrap_err();
        step!(
            "cleanup_prefix",
            m.cleanup_prefix(
                &seq,
                &m.assume_sequence(&seq, SequenceOperation::Cleanup).unwrap()
            ),
            true,
            -1
        )
        .unwrap();
        step!("release_storage", m.release_storage(&st), true, 0).unwrap();
        let (variant, _) = root(&mut m, &Type::Nominal(enum_id.clone(), vec![]));
        let con = step!(
            "select_variant",
            m.begin(
                &variant,
                &m.assume(&variant, Operation::Begin).unwrap(),
                Some(1),
                Lifecycle::default()
            ),
            true,
            0
        )
        .unwrap();
        let payload = step!("component", m.component(&variant, 0), true, 0).unwrap();
        step!(
            "initialize_payload",
            m.initialize(
                &payload,
                &m.assume(&payload, Operation::Initialize).unwrap(),
                Evidence::Primitive(RawRepresentation::Bits(1)),
                Lifecycle {
                    resource: true,
                    ..Lifecycle::default()
                }
            ),
            true,
            1
        )
        .unwrap();
        let value = step!(
            "commit_variant",
            m.commit(
                &con,
                &m.assume(&variant, Operation::Commit).unwrap(),
                "Some invariant"
            ),
            true,
            0
        )
        .unwrap();
        step!(
            "destroy_variant",
            m.destroy(&value, &m.assume(&variant, Operation::Destroy).unwrap()),
            true,
            -1
        )
        .unwrap();
        let con = step!(
            "select_variant",
            m.begin(
                &variant,
                &m.assume(&variant, Operation::Begin).unwrap(),
                Some(0),
                Lifecycle::default()
            ),
            true,
            0
        )
        .unwrap();
        step!("inactive_payload", m.condition(&payload), false, 0).unwrap_err();
        let none = step!(
            "commit_variant",
            m.commit(
                &con,
                &m.assume(&variant, Operation::Commit).unwrap(),
                "None invariant"
            ),
            true,
            0
        )
        .unwrap();
        step!(
            "destroy_variant",
            m.destroy(&none, &m.assume(&variant, Operation::Destroy).unwrap()),
            true,
            0
        )
        .unwrap();
        let result = step!(
            "final_value_observation",
            m.validate_value(if good { &current } else { &old }),
            good,
            0
        );
        stats.record(&result, good);
        step!(
            "destroy",
            m.destroy(&current, &m.assume(&dest, Operation::Destroy).unwrap()),
            true,
            -1
        )
        .unwrap();
        assert_eq!(debt, 0);
        stats.check(&m);
    }
    stats.print(20000);
    let ops = operations
        .iter()
        .map(|(k, v)| format!("\"{k}\":{v}"))
        .collect::<Vec<_>>()
        .join(",");
    let diags = diagnostics
        .iter()
        .map(|(k, v)| format!("\"{k}\":{v}"))
        .collect::<Vec<_>>()
        .join(",");
    println!("LAB004_STATS {{\"domain\":\"combined_commands\",\"histories\":20000,\"commands\":{commands},\"primary_calls\":{commands},\"harness_rejections\":0,\"success\":{success},\"rejected\":{rejected},\"invariant_checks\":{checks},\"final_checks\":20000,\"obligations_established\":{established},\"obligations_discharged\":{discharged},\"operations\":{{{ops}}},\"diagnostics\":{{{diags}}}}}");
}
