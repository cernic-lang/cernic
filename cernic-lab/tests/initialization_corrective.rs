use cernic_lab::{
    initialization::*,
    representation::{aggregate::*, provenance::*, target::TargetConfig},
    Context, PointerKind, Primitive, Type,
};

fn model<'a, 's>(registry: &'a StructRegistry<'s>) -> StorageModel<'a, 's> {
    StorageModel::new(
        registry,
        TargetConfig::lab_le64().validate().unwrap(),
        PlacementPolicy::AlignmentDescending,
        SumPolicy::Explicit,
        Limits::default(),
    )
    .unwrap()
}
fn root(m: &mut StorageModel<'_, '_>, ty: &Type) -> PlaceId {
    let base = 0x10000 + m.metrics().storage as u64 * 0x10000;
    let storage = m
        .establish_storage(base, 4096, 16, Origin::Internal)
        .unwrap();
    let pointer = m
        .universe()
        .pointer(
            &storage,
            base,
            PointerKind::RawMutable,
            Restriction::Mutable,
        )
        .unwrap();
    m.establish_root(&pointer, ty, &m.assume_root(&pointer).unwrap(), true)
        .unwrap()
}
fn scalar() -> Type {
    Type::Primitive(Primitive::U32)
}
fn begin(m: &mut StorageModel<'_, '_>, p: &PlaceId, variant: Option<usize>) -> ConstructionId {
    m.begin(
        p,
        &m.assume(p, Operation::Begin).unwrap(),
        variant,
        Lifecycle::default(),
    )
    .unwrap()
}
fn initialize(
    m: &mut StorageModel<'_, '_>,
    p: &PlaceId,
    a: &Assumption,
) -> cernic_lab::initialization::Result<ValueId> {
    m.initialize(
        p,
        a,
        Evidence::Trusted("bounded valid resource fixture"),
        Lifecycle {
            resource: true,
            ..Lifecycle::default()
        },
    )
}

#[test]
fn f53_vacant_component_assumption_does_not_survive_failed_parent() {
    let context = Context::default();
    let registry = StructRegistry::new(&context);
    let mut m = model(&registry);
    let parent = root(&mut m, &Type::Tuple(vec![scalar()]));
    let c1 = begin(&mut m, &parent, None);
    let component = m.component(&parent, 0).unwrap();
    let a1 = m.assume(&component, Operation::Initialize).unwrap();
    println!("F53 original construction={c1:?} component={component:?} assumption={a1:?}");
    m.fail(&c1, &m.assume(&parent, Operation::Fail).unwrap())
        .unwrap();
    let c2 = begin(&mut m, &parent, None);
    let queried = m.component(&parent, 0).unwrap();
    let current = m.assume(&queried, Operation::Initialize).unwrap();
    assert_eq!(component, queried);
    assert_ne!(c1, c2);
    println!("F53 subsequent construction={c2:?} component={queried:?} assumption={current:?}");
    let before = m.metrics();
    let events = m.events().to_vec();
    let outcome = initialize(&mut m, &component, &a1);
    let rejected = outcome.is_err();
    println!(
        "F53 stale outcome={outcome:?} condition={:?} before={before:?} after={:?}",
        m.condition(&component).unwrap(),
        m.metrics()
    );
    if rejected {
        assert_eq!(outcome.unwrap_err().category, Category::Assumption);
        assert_eq!(m.metrics(), before);
        assert_eq!(m.events(), events);
        assert_eq!(m.condition(&component).unwrap(), Condition::Vacant);
        initialize(&mut m, &component, &current).unwrap();
    } else {
        // Preserve the real failing observation, then demonstrate a fresh
        // applicable assumption in a clean construction before the assertion.
        m.fail(&c2, &m.assume(&parent, Operation::Fail).unwrap())
            .unwrap();
        let c3 = begin(&mut m, &parent, None);
        let fresh = m.assume(&component, Operation::Initialize).unwrap();
        initialize(&mut m, &component, &fresh).unwrap();
        println!("F53 fresh control after cleanup construction={c3:?} assumption={fresh:?}");
    }
    assert_eq!(m.condition(&component).unwrap(), Condition::Initialized);
    assert_eq!(m.metrics().outstanding, 1);
    m.check_invariants().unwrap();
    println!("F53 fresh assumption succeeded; stale_rejected={rejected}");
    assert!(
        rejected,
        "F53: expired enclosing construction still authorized the vacant component"
    );
}

fn fresh_initialize(m: &mut StorageModel<'_, '_>, p: &PlaceId) -> ValueId {
    initialize(m, p, &m.assume(p, Operation::Initialize).unwrap()).unwrap()
}
fn commit(m: &mut StorageModel<'_, '_>, p: &PlaceId, c: &ConstructionId) -> ValueId {
    m.commit(
        c,
        &m.assume(p, Operation::Commit).unwrap(),
        "fixture invariant",
    )
    .unwrap()
}
fn reject_initialization(m: &mut StorageModel<'_, '_>, p: &PlaceId, stale: &Assumption) {
    let before = m.metrics();
    let events = m.events().to_vec();
    assert_eq!(initialize(m, p, stale).unwrap_err().code(), "LAB004-E017");
    assert_eq!(m.condition(p).unwrap(), Condition::Vacant);
    assert_eq!(m.metrics(), before);
    assert_eq!(m.events(), events);
    m.check_invariants().unwrap();
}

#[test]
fn nested_failure_scopes_all_ancestors_and_preserves_current_construction() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for fail_outer in [false, true] {
        let mut m = model(&r);
        let p = root(&mut m, &Type::Tuple(vec![Type::Tuple(vec![scalar()])]));
        let mut outer = begin(&mut m, &p, None);
        let inner = m.component(&p, 0).unwrap();
        let old_inner = begin(&mut m, &inner, None);
        let leaf = m.component(&inner, 0).unwrap();
        let stale = m.assume(&leaf, Operation::Initialize).unwrap();
        let (failed, owner) = if fail_outer {
            (&outer, &p)
        } else {
            (&old_inner, &inner)
        };
        m.fail(failed, &m.assume(owner, Operation::Fail).unwrap())
            .unwrap();
        if fail_outer {
            outer = begin(&mut m, &p, None);
        }
        assert_eq!(inner, m.component(&p, 0).unwrap());
        let new_inner = begin(&mut m, &inner, None);
        assert_ne!(old_inner, new_inner);
        assert_eq!(leaf, m.component(&inner, 0).unwrap());
        let fresh = m.assume(&leaf, Operation::Initialize).unwrap();
        reject_initialization(&mut m, &leaf, &stale);
        let before = m.metrics();
        assert_eq!(
            m.commit(
                &old_inner,
                &m.assume(&inner, Operation::Commit).unwrap(),
                "expired"
            )
            .unwrap_err()
            .category,
            Category::ExpiredConstruction
        );
        assert_eq!(m.metrics(), before);
        initialize(&mut m, &leaf, &fresh).unwrap();
        commit(&mut m, &inner, &new_inner);
        commit(&mut m, &p, &outer);
        m.check_invariants().unwrap();
    }
}

#[test]
fn selected_variant_reuse_after_failure_destruction_and_replacement() {
    use cernic_lab::{DeclId, Declaration};
    let mut c = Context::default();
    let id = DeclId::from("F53Choice");
    c.declare(id.clone(), Declaration::Nominal { parameters: vec![] })
        .unwrap();
    let mut r = StructRegistry::new(&c);
    r.insert_enum(EnumDefinition {
        declaration: id.clone(),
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
    for policy in [SumPolicy::Explicit, SumPolicy::NicheAware] {
        for replace in [false, true] {
            let mut m = StorageModel::new(
                &r,
                TargetConfig::lab_le64().validate().unwrap(),
                PlacementPolicy::AlignmentDescending,
                policy,
                Limits::default(),
            )
            .unwrap();
            let ty = Type::Nominal(id.clone(), vec![]);
            let p = root(&mut m, &ty);
            let temp = root(&mut m, &ty);
            let first = begin(&mut m, &p, Some(1));
            let child = m.component(&p, 0).unwrap();
            let stale = m.assume(&child, Operation::Initialize).unwrap();
            m.fail(&first, &m.assume(&p, Operation::Fail).unwrap())
                .unwrap();
            let repeated = begin(&mut m, &p, Some(1));
            assert_eq!(child, m.component(&p, 0).unwrap());
            reject_initialization(&mut m, &child, &stale);
            m.fail(&repeated, &m.assume(&p, Operation::Fail).unwrap())
                .unwrap();
            let none = begin(&mut m, &p, Some(0));
            let mut value = commit(&mut m, &p, &none);
            if replace {
                let prep = m
                    .reserve_replacement(&value, &temp, &m.assume(&p, Operation::Replace).unwrap())
                    .unwrap();
                let tc = begin(&mut m, &temp, Some(0));
                commit(&mut m, &temp, &tc);
                value = m.commit_replacement(&prep).unwrap();
            }
            m.destroy(&value, &m.assume(&p, Operation::Destroy).unwrap())
                .unwrap();
            let current = begin(&mut m, &p, Some(1));
            assert_eq!(child, m.component(&p, 0).unwrap());
            let fresh = m.assume(&child, Operation::Initialize).unwrap();
            reject_initialization(&mut m, &child, &stale);
            initialize(&mut m, &child, &fresh).unwrap();
            let value = commit(&mut m, &p, &current);
            m.destroy(&value, &m.assume(&p, Operation::Destroy).unwrap())
                .unwrap();
            assert_eq!(m.metrics().outstanding, 0);
            m.check_invariants().unwrap();
        }
    }
}

#[test]
fn same_construction_sibling_progress_and_unrelated_model_scope() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let mut foreign = model(&r);
    let ty = Type::Tuple(vec![scalar(), scalar()]);
    let p = root(&mut m, &ty);
    let fp = root(&mut foreign, &ty);
    let con = begin(&mut m, &p, None);
    begin(&mut foreign, &fp, None);
    let left = m.component(&p, 0).unwrap();
    let right = m.component(&p, 1).unwrap();
    let fr = foreign.component(&fp, 1).unwrap();
    let current = m.assume(&right, Operation::Initialize).unwrap();
    let other_model = foreign.assume(&fr, Operation::Initialize).unwrap();
    let unrelated = root(&mut m, &scalar());
    let unrelated_a = m.assume(&unrelated, Operation::Initialize).unwrap();
    fresh_initialize(&mut m, &left); // Advances parent revision, not its lifetime.
    assert_eq!(right, m.component(&p, 1).unwrap());
    reject_initialization(&mut m, &right, &other_model);
    initialize(&mut m, &right, &current).unwrap();
    commit(&mut m, &p, &con);
    initialize(&mut m, &unrelated, &unrelated_a).unwrap();
    m.check_invariants().unwrap();
}

#[test]
fn parent_commit_expires_construction_scoped_child_mutation() {
    use cernic_lab::representation::validity::RawRepresentation::Bits;
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let p = root(&mut m, &Type::Tuple(vec![scalar()]));
    let con = begin(&mut m, &p, None);
    let child = m.component(&p, 0).unwrap();
    let value = fresh_initialize(&mut m, &child);
    let stale = m.assume(&child, Operation::Mutate).unwrap();
    commit(&mut m, &p, &con);
    let fresh = m.assume(&child, Operation::Mutate).unwrap();
    let before = m.metrics();
    let events = m.events().to_vec();
    let result = m.mutate(&value, &stale, Bits(7));
    println!("commit lifetime stale={stale:?} fresh={fresh:?} result={result:?}");
    assert_eq!(result.unwrap_err().category, Category::Assumption);
    assert_eq!(m.metrics(), before);
    assert_eq!(m.events(), events);
    m.validate_value(&value).unwrap();
    m.mutate(&value, &fresh, Bits(9)).unwrap();
    assert_eq!(m.raw_value(&value).unwrap(), Some(Bits(9)));
    m.check_invariants().unwrap();
}

#[test]
fn complete_parent_replacement_and_destruction_expire_child_evidence() {
    use cernic_lab::representation::validity::RawRepresentation::Bits;
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let ty = Type::Tuple(vec![scalar()]);
    let p = root(&mut m, &ty);
    let temp = root(&mut m, &ty);
    let con = begin(&mut m, &p, None);
    let child = m.component(&p, 0).unwrap();
    let old_child = fresh_initialize(&mut m, &child);
    let whole = commit(&mut m, &p, &con);
    let stale = m.assume(&child, Operation::Mutate).unwrap();
    let prep = m
        .reserve_replacement(&whole, &temp, &m.assume(&p, Operation::Replace).unwrap())
        .unwrap();
    let before = m.metrics();
    let events = m.events().to_vec();
    assert_eq!(
        m.mutate(&old_child, &stale, Bits(2)).unwrap_err().category,
        Category::Replacement
    );
    assert_eq!(m.metrics(), before);
    assert_eq!(m.events(), events);
    let tc = begin(&mut m, &temp, None);
    let temporary_child = m.component(&temp, 0).unwrap();
    fresh_initialize(&mut m, &temporary_child);
    commit(&mut m, &temp, &tc);
    let new_whole = m.commit_replacement(&prep).unwrap(); // Reservation survived rejection.
    assert_eq!(child, m.component(&p, 0).unwrap());
    assert_eq!(
        m.validate_value(&old_child).unwrap_err().category,
        Category::ExpiredValue
    );
    let new_child = m.observe(&child).unwrap();
    let fresh = m.assume(&child, Operation::Mutate).unwrap();
    let before = m.metrics();
    let events = m.events().to_vec();
    assert_eq!(
        m.mutate(&new_child, &stale, Bits(3)).unwrap_err().category,
        Category::Assumption
    );
    assert_eq!(m.metrics(), before);
    assert_eq!(m.events(), events);
    m.mutate(&new_child, &fresh, Bits(4)).unwrap();
    let stale_after_destroy = m.assume(&child, Operation::Mutate).unwrap();
    m.destroy(&new_whole, &m.assume(&p, Operation::Destroy).unwrap())
        .unwrap();
    let next = begin(&mut m, &p, None);
    let latest_child = fresh_initialize(&mut m, &child);
    commit(&mut m, &p, &next);
    assert_eq!(
        m.validate_value(&new_child).unwrap_err().category,
        Category::ExpiredValue
    );
    let before = m.metrics();
    assert_eq!(
        m.mutate(&latest_child, &stale_after_destroy, Bits(5))
            .unwrap_err()
            .category,
        Category::Assumption
    );
    assert_eq!(m.metrics(), before);
    m.mutate(
        &latest_child,
        &m.assume(&child, Operation::Mutate).unwrap(),
        Bits(6),
    )
    .unwrap();
    m.check_invariants().unwrap();
}

#[test]
fn partial_transfer_scopes_condition_but_not_unrelated_sibling_revision() {
    use cernic_lab::representation::validity::RawRepresentation::Bits;
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let p = root(&mut m, &Type::Tuple(vec![scalar(), scalar(), scalar()]));
    let dst1 = root(&mut m, &scalar());
    let dst2 = root(&mut m, &scalar());
    let con = m
        .begin(
            &p,
            &m.assume(&p, Operation::Begin).unwrap(),
            None,
            Lifecycle {
                partial_transfer: true,
                ..Lifecycle::default()
            },
        )
        .unwrap();
    let children: Vec<_> = (0..3).map(|i| m.component(&p, i).unwrap()).collect();
    let values: Vec<_> = children
        .iter()
        .map(|p| fresh_initialize(&mut m, p))
        .collect();
    let whole = commit(&mut m, &p, &con);
    let stale = m.assume(&children[2], Operation::Mutate).unwrap();
    m.transfer(
        &values[0],
        &dst1,
        &m.assume(&children[0], Operation::Transfer).unwrap(),
        &m.assume(&dst1, Operation::Transfer).unwrap(),
    )
    .unwrap();
    let current = m.assume(&children[2], Operation::Mutate).unwrap();
    let before = m.metrics();
    let events = m.events().to_vec();
    let result = m.mutate(&values[2], &stale, Bits(2));
    println!("partial lifetime stale={stale:?} fresh={current:?} result={result:?}");
    assert_eq!(result.unwrap_err().category, Category::Assumption);
    assert_eq!(m.metrics(), before);
    assert_eq!(m.events(), events);
    assert_eq!(
        m.validate_value(&whole).unwrap_err().category,
        Category::ExpiredValue
    );
    m.transfer(
        &values[1],
        &dst2,
        &m.assume(&children[1], Operation::Transfer).unwrap(),
        &m.assume(&dst2, Operation::Transfer).unwrap(),
    )
    .unwrap();
    m.mutate(&values[2], &current, Bits(3)).unwrap();
    assert_eq!(m.metrics().outstanding, 3);
    m.destroy_partial(&p, &m.assume(&p, Operation::Destroy).unwrap())
        .unwrap();
    for dst in [&dst1, &dst2] {
        m.destroy(
            &m.observe(dst).unwrap(),
            &m.assume(dst, Operation::Destroy).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(m.metrics().outstanding, 0);
    m.check_invariants().unwrap();
}

#[test]
fn sequence_reuse_keeps_place_but_expires_value_and_transition_evidence() {
    use cernic_lab::representation::validity::RawRepresentation::Bits;
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let storage = m
        .establish_storage(0x10000, 64, 8, Origin::Internal)
        .unwrap();
    let pointer = m
        .universe()
        .pointer(
            &storage,
            0x10000,
            PointerKind::RawMutable,
            Restriction::Mutable,
        )
        .unwrap();
    let seq = m
        .establish_prefix(&pointer, &scalar(), 2, &m.assume_root(&pointer).unwrap())
        .unwrap();
    let stale_append = m.assume_sequence(&seq, SequenceOperation::Append).unwrap();
    let old = m
        .append(
            &seq,
            &stale_append,
            Evidence::Primitive(Bits(1)),
            Lifecycle::default(),
        )
        .unwrap();
    let child = m.events().last().unwrap().place.clone();
    let stale = m.assume(&child, Operation::Mutate).unwrap();
    m.pop(
        &seq,
        &m.assume_sequence(&seq, SequenceOperation::Pop).unwrap(),
    )
    .unwrap();
    let before = m.metrics();
    assert_eq!(
        m.append(
            &seq,
            &stale_append,
            Evidence::Primitive(Bits(2)),
            Lifecycle::default()
        )
        .unwrap_err()
        .category,
        Category::Assumption
    );
    assert_eq!(m.metrics(), before);
    let new = m
        .append(
            &seq,
            &m.assume_sequence(&seq, SequenceOperation::Append).unwrap(),
            Evidence::Primitive(Bits(3)),
            Lifecycle::default(),
        )
        .unwrap();
    assert_eq!(child, m.events().last().unwrap().place);
    assert_ne!(old, new);
    assert_eq!(
        m.validate_value(&old).unwrap_err().category,
        Category::ExpiredValue
    );
    let before = m.metrics();
    assert_eq!(
        m.mutate(&new, &stale, Bits(4)).unwrap_err().category,
        Category::Assumption
    );
    assert_eq!(m.metrics(), before);
    m.mutate(&new, &m.assume(&child, Operation::Mutate).unwrap(), Bits(5))
        .unwrap();
    m.check_invariants().unwrap();
}

#[test]
fn outer_commit_invalidates_deep_assumption_without_disturbing_reservation() {
    use cernic_lab::representation::validity::RawRepresentation::Bits;
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let p = root(&mut m, &Type::Tuple(vec![Type::Tuple(vec![scalar()])]));
    let outer = begin(&mut m, &p, None);
    let inner = m.component(&p, 0).unwrap();
    let ic = begin(&mut m, &inner, None);
    let leaf = m.component(&inner, 0).unwrap();
    let value = fresh_initialize(&mut m, &leaf);
    commit(&mut m, &inner, &ic);
    let stale = m.assume(&leaf, Operation::Mutate).unwrap();
    commit(&mut m, &p, &outer); // Immediate parent's state remains unchanged.
    let fresh = m.assume(&leaf, Operation::Mutate).unwrap();
    let independent = root(&mut m, &scalar());
    let temporary = root(&mut m, &scalar());
    let independent_value = fresh_initialize(&mut m, &independent);
    let prep = m
        .reserve_replacement(
            &independent_value,
            &temporary,
            &m.assume(&independent, Operation::Replace).unwrap(),
        )
        .unwrap();
    let before = m.metrics();
    let events = m.events().to_vec();
    assert_eq!(
        m.mutate(&value, &stale, Bits(8)).unwrap_err().category,
        Category::Assumption
    );
    assert_eq!(m.metrics(), before);
    assert_eq!(m.events(), events);
    assert_eq!(
        m.mutate(
            &independent_value,
            &m.assume(&independent, Operation::Mutate).unwrap(),
            Bits(1)
        )
        .unwrap_err()
        .category,
        Category::Replacement
    );
    assert_eq!(m.metrics(), before);
    m.fail_replacement(&prep).unwrap();
    m.mutate(&value, &fresh, Bits(9)).unwrap();
    m.check_invariants().unwrap();
}
