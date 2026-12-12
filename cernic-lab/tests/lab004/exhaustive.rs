use crate::support004::*;
use cernic_lab::{DeclId, Declaration};
#[test]
fn exhaustive_a_aggregate_subsets_511() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut cases = 0;
    let mut predicates = 0;
    let mut rejections = 0;
    for n in 0..=8 {
        let ty = Type::Tuple(vec![scalar(); n]);
        for mask in 0..(1 << n) {
            cases += 1;
            let mut m = model(&r);
            let (p, _) = root(&mut m, &ty);
            let con = begin(&mut m, &p, None);
            for i in 0..n {
                let ch = m.component(&p, i).unwrap();
                if mask & (1 << i) != 0 {
                    initialize(&mut m, &ch, false);
                    let before = m.metrics();
                    assert!(m
                        .initialize(
                            &ch,
                            &m.assume(&ch, Operation::Initialize).unwrap(),
                            Evidence::Trusted("duplicate"),
                            Lifecycle::default()
                        )
                        .is_err());
                    assert_eq!(before, m.metrics());
                    rejections += 1;
                }
                assert_eq!(
                    m.condition(&ch).unwrap(),
                    if mask & (1 << i) != 0 {
                        Condition::Initialized
                    } else {
                        Condition::Vacant
                    }
                );
                predicates += 1;
            }
            let outcome = m.commit(
                &con,
                &m.assume(&p, Operation::Commit).unwrap(),
                "all semantic invariants assumed",
            );
            assert_eq!(outcome.is_ok(), mask == (1 << n) - 1);
            predicates += 1;
            m.check_invariants().unwrap();
        }
    }
    assert_eq!(cases, 511);
    println!("LAB004_STATS {{\"domain\":\"A\",\"cases\":{cases},\"membership_and_completion_checks\":{predicates},\"duplicate_rejections\":{rejections}}}");
}
fn permutations(v: &mut [usize], start: usize, out: &mut Vec<Vec<usize>>) {
    if start == v.len() {
        out.push(v.to_vec());
        return;
    }
    for i in start..v.len() {
        v.swap(start, i);
        permutations(v, start + 1, out);
        v.swap(start, i);
    }
}
#[test]
fn exhaustive_b_permutations_failure_positions_5913() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut cases = 0;
    let mut discharged = 0;
    for n in 0..=6 {
        let mut perms = vec![];
        permutations(&mut (0..n).collect::<Vec<_>>(), 0, &mut perms);
        for order in perms {
            for stop in 0..=n {
                cases += 1;
                let mut m = model(&r);
                let (p, _) = root(&mut m, &Type::Tuple(vec![scalar(); n]));
                let con = m
                    .begin(
                        &p,
                        &m.assume(&p, Operation::Begin).unwrap(),
                        None,
                        Lifecycle {
                            custom_destructor: true,
                            ..Lifecycle::default()
                        },
                    )
                    .unwrap();
                let mut expected = vec![];
                for &i in &order[..stop] {
                    let ch = m.component(&p, i).unwrap();
                    initialize(&mut m, &ch, true);
                    expected.insert(0, ch);
                }
                let start = m.events().len();
                m.fail(&con, &m.assume(&p, Operation::Fail).unwrap())
                    .unwrap();
                let actual: Vec<_> = m.events()[start..]
                    .iter()
                    .filter(|e| e.kind == EventKind::Destroy)
                    .map(|e| e.place.clone())
                    .collect();
                assert_eq!(actual, expected);
                assert!(!m.events()[start..]
                    .iter()
                    .any(|e| e.kind == EventKind::CustomDestroy));
                assert_eq!(m.metrics().outstanding, 0);
                discharged += stop;
                m.check_invariants().unwrap();
            }
        }
    }
    assert_eq!(cases, 5913);
    println!("LAB004_STATS {{\"domain\":\"B\",\"cases\":{cases},\"obligations_established_and_discharged\":{discharged}}}");
}
#[test]
fn exhaustive_c_prefix_membership_12529() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut cases = 0;
    for capacity in 0..=32 {
        for len in 0..=capacity {
            for position in 0..=capacity {
                cases += 1;
                let mut m = model(&r);
                let id = m.establish_storage(4096, 256, 8, Origin::Internal).unwrap();
                let p = m
                    .universe()
                    .pointer(&id, 4096, PointerKind::RawMutable, Restriction::Mutable)
                    .unwrap();
                let seq = m
                    .establish_prefix(&p, &scalar(), capacity, &m.assume_root(&p).unwrap())
                    .unwrap();
                // Oracle uses an explicit per-element initialized vector.
                let expected: Vec<_> = (0..capacity).map(|i| i < len).collect();
                for _ in 0..len {
                    m.append(
                        &seq,
                        &m.assume_sequence(&seq, SequenceOperation::Append).unwrap(),
                        Evidence::Trusted("uniform valid primitive"),
                        Lifecycle::default(),
                    )
                    .unwrap();
                }
                assert_eq!(
                    m.membership(&seq, position).unwrap(),
                    if position == capacity {
                        Membership::Ending
                    } else if expected[position as usize] {
                        Membership::Initialized
                    } else {
                        Membership::Vacant
                    }
                );
                assert_eq!(m.prefix_value(&seq, position).is_ok(), position < len);
                let append = m.append(
                    &seq,
                    &m.assume_sequence(&seq, SequenceOperation::Append).unwrap(),
                    Evidence::Trusted("valid"),
                    Lifecycle::default(),
                );
                assert_eq!(append.is_ok(), len < capacity);
                if append.is_ok() {
                    m.pop(
                        &seq,
                        &m.assume_sequence(&seq, SequenceOperation::Pop).unwrap(),
                    )
                    .unwrap();
                }
                assert_eq!(
                    m.pop(
                        &seq,
                        &m.assume_sequence(&seq, SequenceOperation::Pop).unwrap()
                    )
                    .is_ok(),
                    len > 0
                );
                m.check_invariants().unwrap();
            }
        }
    }
    assert_eq!(cases, 12529);
    println!("LAB004_STATS {{\"domain\":\"C\",\"cases\":{cases},\"membership_observation_append_pop_checks\":{}}}",cases*4);
}
#[test]
fn exhaustive_d_selected_variant_subsets_310() {
    let mut cases = 0;
    for variants in 1..=4 {
        for payload in 0..=4 {
            let mut c = Context::default();
            let id = DeclId::from("Variants");
            c.declare(id.clone(), Declaration::Nominal { parameters: vec![] })
                .unwrap();
            let mut r = StructRegistry::new(&c);
            r.insert_enum(EnumDefinition {
                declaration: id.clone(),
                variants: (0..variants)
                    .map(|v| VariantDefinition {
                        name: format!("V{v}"),
                        payload: VariantPayload::Positional(vec![
                            FieldTypeExpr::Concrete(scalar());
                            payload
                        ]),
                    })
                    .collect(),
            })
            .unwrap();
            for selected in 0..variants {
                for mask in 0..(1 << payload) {
                    cases += 1;
                    let mut m = model(&r);
                    let (p, _) = root(&mut m, &Type::Nominal(id.clone(), vec![]));
                    let inactive = if variants > 1 && payload > 0 {
                        let prior = begin(&mut m, &p, Some((selected + 1) % variants));
                        let child = m.component(&p, 0).unwrap();
                        let authority = m.assume(&child, Operation::Initialize).unwrap();
                        m.fail(&prior, &m.assume(&p, Operation::Fail).unwrap())
                            .unwrap();
                        Some((child, authority))
                    } else {
                        None
                    };
                    let con = begin(&mut m, &p, Some(selected));
                    if let Some((child, authority)) = inactive {
                        assert_eq!(
                            m.initialize(
                                &child,
                                &authority,
                                Evidence::Trusted("inactive"),
                                Lifecycle::default()
                            )
                            .unwrap_err()
                            .category,
                            Category::Variant
                        );
                    }
                    for i in 0..payload {
                        let ch = m.component(&p, i).unwrap();
                        if mask & (1 << i) != 0 {
                            initialize(&mut m, &ch, true);
                        }
                    }
                    assert_eq!(m.selected_variant(&p).unwrap(), Some(selected));
                    let complete = mask == (1 << payload) - 1;
                    let result = m.commit(
                        &con,
                        &m.assume(&p, Operation::Commit).unwrap(),
                        "selected payload valid",
                    );
                    assert_eq!(result.is_ok(), complete);
                    if let Ok(v) = result {
                        destroy(&mut m, &p, &v);
                    } else {
                        m.fail(&con, &m.assume(&p, Operation::Fail).unwrap())
                            .unwrap();
                    }
                    assert_eq!(m.metrics().outstanding, 0);
                    m.check_invariants().unwrap();
                }
            }
        }
    }
    assert_eq!(cases, 310);
    println!("LAB004_STATS {{\"domain\":\"D\",\"cases\":{cases}}}");
}
#[test]
fn exhaustive_e_primitive_initialization_1114368() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut cases = 0;
    let mut success = 0;
    let mut rejected = 0;
    for (primitive, last) in [(Primitive::Bool, 255), (Primitive::Char, 0x10ffff)] {
        for bits in 0..=last {
            cases += 1;
            let expected = if primitive == Primitive::Bool {
                bits <= 1
            } else {
                !(0xd800..=0xdfff).contains(&bits)
            };
            let mut m = model(&r);
            let (p, _) = root(&mut m, &Type::Primitive(primitive));
            let result = m.initialize(
                &p,
                &m.assume(&p, Operation::Initialize).unwrap(),
                Evidence::Primitive(RawRepresentation::Bits(bits)),
                Lifecycle::default(),
            );
            assert_eq!(result.is_ok(), expected);
            assert_eq!(
                m.condition(&p).unwrap(),
                if expected {
                    Condition::Initialized
                } else {
                    Condition::Vacant
                }
            );
            if let Ok(v) = result {
                success += 1;
                m.validate_value(&v).unwrap();
            } else {
                rejected += 1;
                assert_eq!(m.metrics().events, 0);
            }
            m.check_invariants().unwrap();
        }
    }
    assert_eq!(cases, 1114368);
    assert_eq!(success, 1112066);
    println!("LAB004_STATS {{\"domain\":\"E\",\"cases\":{cases},\"initialization_calls\":{cases},\"success\":{success},\"rejected\":{rejected},\"invariant_checks\":{cases}}}");
}
#[test]
fn exhaustive_g_independent_static_join_table_16() {
    use StaticCondition::*;
    let states = [Vacant, Initialized, Conditional, Unreachable];
    let table = [
        [Vacant, Conditional, Conditional, Vacant],
        [Conditional, Initialized, Conditional, Initialized],
        [Conditional, Conditional, Conditional, Conditional],
        [Vacant, Initialized, Conditional, Unreachable],
    ];
    for i in 0..4 {
        for j in 0..4 {
            assert_eq!(join(states[i], states[j]), table[i][j]);
        }
    }
    println!("LAB004_STATS {{\"domain\":\"G\",\"cases\":16}}");
}
