use cernic_lab::representation::{
    layout::{Layout, ValidatedLayout},
    provenance::*,
    target::TargetConfig,
};
use cernic_lab::PointerKind::*;

fn layout(size: u64, alignment: u64) -> ValidatedLayout {
    ValidatedLayout::try_from(Layout { size, alignment }).unwrap()
}
fn universe() -> Universe {
    Universe::new(
        TargetConfig::lab_le64().validate().unwrap(),
        ProvenanceLimits::default(),
    )
    .unwrap()
}

#[test]
fn f36_ending_boundary_cannot_become_a_new_element() {
    let mut u = universe();
    let storage = u.establish(0x1000, 16, 4, Origin::Internal).unwrap();
    let root = u
        .pointer(&storage, 0x1000, RawRead, Restriction::Read)
        .unwrap();
    let sequence = u.establish_sequence(&root, layout(4, 4), 1).unwrap();
    let end = u.move_elements(&sequence, 1).unwrap();
    let prior = u.numerical_prerequisites(&end, layout(4, 4)).unwrap_err();
    assert_eq!(prior.code(), "LAB007-E060");
    println!(
        "F36 original address={:#x} position={:?} prerequisites={} sequence_records={}",
        end.address(),
        end.logical_position(),
        prior.code(),
        u.sequence_count()
    );
    let result = u.establish_sequence(&end, layout(4, 4), 1);
    match &result {
        Ok(new) => println!("F36 re-established address={:#x} position={:?} prerequisites_ok={} sequence_records={}", new.address(), new.logical_position(), u.numerical_prerequisites(new, layout(4, 4)).is_ok(), u.sequence_count()),
        Err(error) => println!("F36 rejected={} original_position={:?} sequence_records={}", error.code(), end.logical_position(), u.sequence_count()),
    }
    assert!(
        result.is_err(),
        "F36: sequence ending boundary reset to a new element"
    );
    assert_eq!(result.unwrap_err().code(), "LAB007-E061");
    assert_eq!(u.sequence_count(), 1);
    assert_eq!(end.address(), 0x1004);
    assert_eq!(end.logical_position(), Some(1));
}

fn reject_unchanged(u: &mut Universe, p: &AbstractPointer, count: u64, code: &str) {
    let before = p.clone();
    let records = u.sequence_count();
    let storage_count = u.storage_count();
    let storage = match p.relationship() {
        Relationship::Storage { id, .. } => {
            Some((id.clone(), u.storage_record(id).unwrap().clone()))
        }
        _ => None,
    };
    let error = u.establish_sequence(p, layout(4, 4), count).unwrap_err();
    assert_eq!(error.code(), code);
    assert_eq!(u.sequence_count(), records);
    assert_eq!(u.storage_count(), storage_count);
    assert_eq!(p, &before); // Includes range, restriction, depth, identity and position.
    if let Some((id, prior)) = storage {
        assert_eq!(u.storage_record(&id).unwrap(), &prior);
    }
}

#[test]
fn f36_elements_empty_and_zero_sized_sequences_cannot_reset() {
    for (kind, restriction) in [
        (RawRead, Restriction::Read),
        (RawMutable, Restriction::Mutable),
    ] {
        let mut u = universe();
        let id = u.establish(0x1000, 16, 4, Origin::Internal).unwrap();
        let root = u.pointer(&id, 0x1000, kind, restriction).unwrap();
        let ordinary = u.establish_sequence(&root, layout(4, 4), 1).unwrap();
        let ordinary_end = u.move_elements(&ordinary, 1).unwrap();
        let empty = u.establish_sequence(&root, layout(4, 4), 0).unwrap();
        let zst = u.establish_sequence(&root, layout(0, 4), 2).unwrap();
        let zst_end = u.move_elements(&zst, 2).unwrap();
        for source in [&ordinary, &ordinary_end, &empty, &zst, &zst_end] {
            for requested_count in [0, 1, 2] {
                reject_unchanged(&mut u, source, requested_count, "LAB007-E061");
            }
            assert_eq!(source.restriction(), restriction);
        }
        assert!(u.numerical_prerequisites(&ordinary, layout(4, 4)).is_ok());
        assert!(u.numerical_prerequisites(&zst, layout(0, 4)).is_ok());
        for boundary in [&ordinary_end, &empty, &zst_end] {
            assert_eq!(
                u.numerical_prerequisites(boundary, layout(0, 1))
                    .unwrap_err()
                    .code(),
                "LAB007-E060"
            );
        }
        assert_eq!(u.distance(&ordinary, &ordinary_end).unwrap(), 1);
        assert_eq!(u.distance(&zst, &zst_end).unwrap(), 2);
        assert_eq!(
            u.move_elements(&ordinary_end, -1)
                .unwrap()
                .logical_position(),
            Some(0)
        );
        assert_eq!(
            u.move_elements(&zst_end, -2).unwrap().logical_position(),
            Some(0)
        );
    }
}

#[test]
fn f36_range_address_and_movement_compositions_preserve_sequence_bounds() {
    let mut u = universe();
    let id = u.establish(0x1000, 16, 4, Origin::Internal).unwrap();
    let root = u
        .pointer(&id, 0x1000, RawMutable, Restriction::Mutable)
        .unwrap();
    let seq = u.establish_sequence(&root, layout(4, 4), 1).unwrap();
    let end = u.move_elements(&seq, 1).unwrap();
    let Relationship::Storage { permitted, .. } = end.relationship() else {
        panic!()
    };
    // Physical containment is deliberately broader than this sequence's extent.
    assert_eq!((permitted.start(), permitted.end()), (0x1000, 0x1010));
    let unchanged_address = u.derive_with_address(&end, 0x1004).unwrap();
    let narrowed = u
        .derive(
            &unchanged_address,
            Range::new(0x1004, 0x1008).unwrap(),
            0x1004,
            Restriction::Read,
        )
        .unwrap();
    let narrowed_address = u.derive_with_address(&narrowed, 0x1004).unwrap();
    let zero_movement = u.move_elements(&narrowed_address, 0).unwrap();
    for p in [
        &unchanged_address,
        &narrowed,
        &narrowed_address,
        &zero_movement,
    ] {
        assert_eq!(p.sequence_id(), seq.sequence_id());
        assert_eq!(p.logical_position(), Some(1));
        reject_unchanged(&mut u, p, 1, "LAB007-E061");
        assert_eq!(
            u.numerical_prerequisites(p, layout(4, 4))
                .unwrap_err()
                .code(),
            "LAB007-E060"
        );
    }
    assert_eq!(
        u.derive_with_address(&end, 0x1008).unwrap_err().code(),
        "LAB007-E059"
    );
    assert_eq!(u.move_elements(&end, 1).unwrap_err().code(), "LAB007-E059");
    assert_eq!(
        u.derive(&narrowed, *permitted, 0x1004, Restriction::Read)
            .unwrap_err()
            .code(),
        "LAB007-E056"
    );
    assert_eq!(
        u.derive(
            &narrowed,
            Range::new(0x1004, 0x1008).unwrap(),
            0x1004,
            Restriction::Mutable
        )
        .unwrap_err()
        .code(),
        "LAB007-E066"
    );
    // Moving back to an existing element is legitimate; it still cannot create
    // a different sequence identity or bypass the ordinary establishment rule.
    let back = u.derive_with_address(&end, 0x1000).unwrap();
    assert_eq!(back.sequence_id(), seq.sequence_id());
    assert_eq!(back.logical_position(), Some(0));
    reject_unchanged(&mut u, &back, 1, "LAB007-E061");
    let lost = u.address_only(end.address(), RawRead).unwrap();
    reject_unchanged(&mut u, &lost, 1, "LAB007-E054");
    let zst = u.establish_sequence(&root, layout(0, 4), 3).unwrap();
    let zend = u.move_elements(&zst, 3).unwrap();
    let zderived = u
        .derive(
            &zend,
            Range::new(0x1000, 0x1000).unwrap(),
            0x1000,
            Restriction::Read,
        )
        .unwrap();
    let zaddress = u.derive_with_address(&zderived, 0x1000).unwrap();
    assert_eq!(zaddress.logical_position(), Some(3));
    assert_eq!(zaddress.sequence_id(), zst.sequence_id());
    reject_unchanged(&mut u, &zaddress, 1, "LAB007-E061");
}

#[test]
fn f36_rejection_does_not_consume_records_or_block_independent_sequences() {
    let mut u = Universe::new(
        TargetConfig::lab_le64().validate().unwrap(),
        ProvenanceLimits {
            sequences: 2,
            ..Default::default()
        },
    )
    .unwrap();
    let id = u.establish(0x1000, 16, 4, Origin::TrustedExternal).unwrap();
    let root = u.pointer(&id, 0x1000, RawRead, Restriction::Read).unwrap();
    let first = u.establish_sequence(&root, layout(4, 4), 1).unwrap();
    let end = u.move_elements(&first, 1).unwrap();
    for _ in 0..32 {
        reject_unchanged(&mut u, &end, 1, "LAB007-E061");
    }
    // Root was retained independently; deriving from it does not erase any
    // sequence relationship. Multiple sequences per storage remain permitted.
    let next_root = u.derive_with_address(&root, 0x1004).unwrap();
    assert!(next_root.sequence_id().is_none());
    let second = u.establish_sequence(&next_root, layout(4, 4), 1).unwrap();
    assert_eq!(u.sequence_count(), 2);
    assert_ne!(first.sequence_id(), second.sequence_id());
    assert_eq!(end.address(), second.address());
    assert_eq!(end.logical_position(), Some(1));
    assert_eq!(second.logical_position(), Some(0));
    assert!(u.numerical_prerequisites(&second, layout(4, 4)).is_ok());
    assert_eq!(
        u.numerical_prerequisites(&end, layout(4, 4))
            .unwrap_err()
            .code(),
        "LAB007-E060"
    );
    assert_eq!(
        u.distance(&first, &second).unwrap_err().code(),
        "LAB007-E061"
    );
    assert_eq!(u.distance(&first, &end).unwrap(), 1);
    assert_eq!(
        u.move_elements(&end, -1).unwrap().logical_position(),
        Some(0)
    );
    reject_unchanged(&mut u, &root, 1, "LAB007-E065");
}

#[test]
fn f36_independent_storage_constraints_and_error_precedence_remain() {
    let mut u = universe();
    let id = u.establish(0x1000, 16, 4, Origin::Internal).unwrap();
    let root = u
        .pointer(&id, 0x1000, RawMutable, Restriction::Mutable)
        .unwrap();
    let narrow = u
        .derive(
            &root,
            Range::new(0x1000, 0x1004).unwrap(),
            0x1000,
            Restriction::Read,
        )
        .unwrap();
    reject_unchanged(&mut u, &narrow, 2, "LAB007-E056");
    let valid = u.establish_sequence(&narrow, layout(4, 4), 1).unwrap();
    assert_eq!(valid.restriction(), Restriction::Read);
    assert_eq!(valid.relationship(), narrow.relationship());
    // Re-establishment wins over a later count/layout/capacity failure.
    reject_unchanged(&mut u, &valid, u64::MAX, "LAB007-E061");
    let mut foreign = universe();
    let before = foreign.sequence_count();
    assert_eq!(
        foreign
            .establish_sequence(&valid, layout(4, 4), 1)
            .unwrap_err()
            .code(),
        "LAB007-E052"
    );
    assert_eq!(foreign.sequence_count(), before);
    u.end(&id).unwrap();
    reject_unchanged(&mut u, &root, 1, "LAB007-E053");
    reject_unchanged(&mut u, &valid, 1, "LAB007-E053");
    assert_eq!(u.storage_record(&id).unwrap().state(), StorageState::Ended);
}
