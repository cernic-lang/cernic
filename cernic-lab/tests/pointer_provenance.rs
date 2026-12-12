use cernic_lab::representation::{
    layout::{Layout, ValidatedLayout},
    pointer::*,
    provenance::*,
    target::*,
};
use cernic_lab::PointerKind::*;
fn target() -> Target {
    TargetConfig::lab_le64().validate().unwrap()
}
fn universe() -> Universe {
    Universe::new(target(), ProvenanceLimits::default()).unwrap()
}
fn l(size: u64, alignment: u64) -> ValidatedLayout {
    ValidatedLayout::try_from(Layout { size, alignment }).unwrap()
}
#[test]
fn lifetime_reuse_universe_and_failed_transition_atomicity() {
    let mut u = universe();
    let a = u.establish(64, 16, 8, Origin::Internal).unwrap();
    let p = u.pointer(&a, 64, RawMutable, Restriction::Mutable).unwrap();
    let snapshot = u.numerical_prerequisites(&p, l(8, 8)).unwrap();
    assert_eq!(snapshot.unverified_obligations().len(), 8);
    assert_eq!(
        u.establish(64, 16, 8, Origin::Internal).unwrap_err().code(),
        "LAB007-E050"
    );
    assert_eq!(u.storage_count(), 1);
    let mut other = universe();
    let foreign = other.establish(64, 16, 8, Origin::Internal).unwrap();
    assert_ne!(a, foreign);
    assert_eq!(u.end(&foreign).unwrap_err().code(), "LAB007-E052");
    u.end(&a).unwrap();
    assert_eq!(u.end(&a).unwrap_err().code(), "LAB007-E053");
    let b = u.establish(64, 16, 8, Origin::TrustedExternal).unwrap();
    assert_ne!(a, b);
    let q = u.pointer(&b, 64, RawRead, Restriction::Read).unwrap();
    assert_eq!(p.numerical_compare(&q), std::cmp::Ordering::Equal);
    assert_eq!(
        u.numerical_prerequisites(&p, l(1, 1)).unwrap_err().code(),
        "LAB007-E053"
    );
    assert_eq!(
        u.numerical_prerequisites(&q, l(1, 1)).unwrap().origin(),
        Origin::TrustedExternal
    );
    assert_eq!(snapshot.storage(), &a); // historic snapshot is not accepted by any operation
}
#[test]
fn derivation_ranges_restrictions_address_conversion_and_alignment() {
    let mut u = universe();
    let id = u.establish(64, 64, 8, Origin::Internal).unwrap();
    let p = u
        .pointer(&id, 64, RawMutable, Restriction::Mutable)
        .unwrap();
    let q = u
        .derive(&p, Range::new(72, 80).unwrap(), 72, Restriction::Read)
        .unwrap();
    assert_eq!(
        u.derive(&q, Range::new(64, 80).unwrap(), 72, Restriction::Read)
            .unwrap_err()
            .code(),
        "LAB007-E056"
    );
    assert_eq!(
        u.derive(&q, Range::new(72, 80).unwrap(), 72, Restriction::Mutable)
            .unwrap_err()
            .code(),
        "LAB007-E066"
    );
    let address = q.address();
    let lost = u.address_only(address, RawRead).unwrap();
    assert_eq!(
        u.numerical_prerequisites(&lost, l(1, 1))
            .unwrap_err()
            .code(),
        "LAB007-E054"
    );
    let misaligned = u.derive_with_address(&q, 73).unwrap();
    assert_eq!(
        u.numerical_prerequisites(&misaligned, l(4, 4))
            .unwrap_err()
            .code(),
        "LAB007-E062"
    );
    assert!(u.numerical_prerequisites(&misaligned, l(1, 1)).is_ok());
    assert_eq!(
        u.derive_with_address(&q, 81).unwrap_err().code(),
        "LAB007-E056"
    );
    assert_eq!(
        u.address_only(72, ReadReference).unwrap_err().code(),
        "LAB007-E067"
    );
}
#[test]
fn checked_intervals_null_distinctions_and_endpoint_domain() {
    let mut u = universe();
    let zero = u.establish(0, 8, 8, Origin::Internal).unwrap();
    assert_eq!(
        u.pointer(&zero, 0, RawRead, Restriction::Read)
            .unwrap_err()
            .code(),
        "LAB007-E055"
    );
    assert!(matches!(
        u.address_only(0, RawRead).unwrap().relationship(),
        Relationship::Null
    ));
    let hi = u.establish(u64::MAX, 1, 1, Origin::Internal).unwrap();
    let p = u
        .pointer(&hi, u64::MAX, RawRead, Restriction::Read)
        .unwrap();
    let p = u.establish_sequence(&p, l(1, 1), 1).unwrap();
    assert_eq!(u.move_elements(&p, 1).unwrap_err().code(), "LAB007-E048");
    assert_eq!(
        u.establish(u64::MAX, 2, 1, Origin::Internal)
            .unwrap_err()
            .code(),
        "LAB007-E049"
    );
    assert_eq!(
        u.establish(65, 1, 8, Origin::Internal).unwrap_err().code(),
        "LAB007-E049"
    );
    let empty1 = u.establish(8, 0, 1, Origin::Internal).unwrap();
    let empty2 = u.establish(8, 0, 1, Origin::Internal).unwrap();
    assert_ne!(empty1, empty2);
    let mut c = target().complete_configuration();
    c.pointers.encoding = Some(WordEncoding { null: 15 });
    let mut nonzero = Universe::new(c.validate().unwrap(), ProvenanceLimits::default()).unwrap();
    let id = nonzero.establish(0, 8, 8, Origin::TrustedExternal).unwrap();
    assert!(nonzero.pointer(&id, 0, RawRead, Restriction::Read).is_ok());
    assert!(matches!(
        nonzero.address_only(15, RawRead).unwrap().relationship(),
        Relationship::Null
    ));
}
#[test]
fn logical_sequence_positions_zst_distance_and_boundaries() {
    for stride in [0, 1, 2, 4, 8, 16] {
        let mut u = universe();
        let id = u.establish(64, 256, 16, Origin::Internal).unwrap();
        let p = u.pointer(&id, 64, RawRead, Restriction::Read).unwrap();
        let seq = u.establish_sequence(&p, l(stride, 1), 4).unwrap();
        let other = u.establish_sequence(&p, l(stride, 1), 4).unwrap();
        let end = u.move_elements(&seq, 4).unwrap();
        assert_eq!(end.logical_position(), Some(4));
        assert_eq!(u.distance(&seq, &end).unwrap(), 4);
        assert_eq!(u.distance(&end, &seq).unwrap(), -4);
        assert_eq!(u.distance(&seq, &other).unwrap_err().code(), "LAB007-E061");
        assert_eq!(
            u.numerical_prerequisites(&end, l(stride, 1))
                .unwrap_err()
                .code(),
            "LAB007-E060"
        );
        assert_eq!(u.move_elements(&end, 1).unwrap_err().code(), "LAB007-E059");
        if stride == 0 {
            assert_eq!(end.address(), seq.address());
            assert_eq!(
                u.derive_with_address(&end, 64).unwrap().logical_position(),
                Some(4)
            );
            assert_eq!(
                u.derive_with_address(&end, 65).unwrap_err().code(),
                "LAB007-E067"
            );
        }
        let empty = u.establish_sequence(&p, l(stride, 1), 0).unwrap();
        assert_eq!(
            u.numerical_prerequisites(&empty, l(0, 1))
                .unwrap_err()
                .code(),
            "LAB007-E060"
        );
        u.end(&id).unwrap();
        assert_eq!(u.distance(&seq, &end).unwrap_err().code(), "LAB007-E053");
    }
}
#[test]
fn extreme_arithmetic_and_bounded_resources() {
    assert_eq!(
        checked_displacement(2, i128::MAX).unwrap_err().code(),
        "LAB007-E057"
    );
    assert_eq!(
        checked_displacement(2, i128::MIN).unwrap_err().code(),
        "LAB007-E057"
    );
    assert_eq!(
        checked_address_add(1, i128::MAX, 64).unwrap_err().code(),
        "LAB007-E058"
    );
    assert_eq!(
        checked_address_add(0, i128::MIN, 64).unwrap_err().code(),
        "LAB007-E058"
    );
    assert_eq!(
        checked_address_add(u64::MAX, 1, 64).unwrap_err().code(),
        "LAB007-E048"
    );
    let mut u = Universe::new(
        target(),
        ProvenanceLimits {
            storage: 1,
            sequences: 1,
            derivation_depth: 2,
            ..Default::default()
        },
    )
    .unwrap();
    let id = u.establish(64, 16, 8, Origin::Internal).unwrap();
    let p = u.pointer(&id, 64, RawRead, Restriction::Read).unwrap();
    let q = u.derive_with_address(&p, 64).unwrap();
    let q = u.derive_with_address(&q, 64).unwrap();
    assert_eq!(
        u.derive_with_address(&q, 64).unwrap_err().code(),
        "LAB007-E065"
    );
    u.establish_sequence(&p, l(1, 1), 1).unwrap();
    assert_eq!(
        u.establish_sequence(&p, l(1, 1), 1).unwrap_err().code(),
        "LAB007-E065"
    );
    u.end(&id).unwrap();
    assert_eq!(
        u.establish(64, 16, 8, Origin::Internal).unwrap_err().code(),
        "LAB007-E065"
    );
    let mut low = Universe::new(
        target(),
        ProvenanceLimits {
            work: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        low.establish(64, 16, 8, Origin::Internal)
            .unwrap_err()
            .code(),
        "LAB007-E065"
    );
    assert_eq!(low.storage_count(), 0);
}
