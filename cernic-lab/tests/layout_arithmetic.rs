mod layout_support;
use cernic_lab::representation::{arithmetic::*, layout::*};
use layout_support::*;

#[test]
fn exhaustive_alignment_1114112_combinations() {
    let mut count = 0u64;
    for offset in 0..=65535 {
        for power in 0..=16 {
            let a = 1u64 << power;
            let (expected, pad) = align_ref(offset, a).unwrap();
            assert_eq!(checked_align_up(offset, a), Ok(expected));
            assert_eq!(checked_padding(offset, a), Ok(pad));
            assert!(expected >= offset && expected % a == 0 && pad < a);
            assert!(expected < a || expected - a < offset);
            count += 1;
        }
    }
    assert_eq!(count, 1_114_112);
    println!("EXHAUSTIVE domain=alignment combinations={count}");
}
#[test]
fn alignment_boundaries_and_padding_without_representable_result() {
    for (n, a, expected) in [
        (0, 1, 0),
        (0, 1 << 63, 0),
        (1, 1 << 63, 1 << 63),
        (1 << 63, 1 << 63, 1 << 63),
        (u64::MAX, 1, u64::MAX),
        (100, 8192, 8192),
        (16, 8, 16),
        (9, 8, 16),
    ] {
        assert_eq!(checked_align_up(n, a), Ok(expected));
    }
    for (n, a) in [((1 << 63) + 1, 1 << 63), (u64::MAX, 2), (u64::MAX, 8)] {
        assert!(matches!(
            checked_align_up(n, a),
            Err(LayoutError::ArithmeticOverflow {
                operation: ArithmeticOperation::AlignUp,
                ..
            })
        ));
    }
    assert_eq!(checked_padding(u64::MAX, 8), Ok(1));
    for a in [0, 3, 6, u64::MAX] {
        assert!(!is_valid_alignment(a));
        assert_eq!(
            checked_padding(10, a),
            Err(LayoutError::InvalidAlignment { alignment: a })
        );
        assert_eq!(
            checked_align_up(0, a),
            Err(LayoutError::InvalidAlignment { alignment: a })
        );
    }
    for power in 0..64 {
        assert!(is_valid_alignment(1u64 << power));
    }
}
#[test]
fn finalization_fixtures_and_intrinsic_invariants() {
    let (t, _) = profile(1);
    let l = t.layout_limits();
    for (n, a, pad, size) in [
        (0, 1, 0, 0),
        (0, 16, 0, 0),
        (1, 1, 0, 1),
        (5, 4, 3, 8),
        (8, 8, 0, 8),
        (9, 8, 7, 16),
        (8, 16, 8, 16),
        (24, 32, 8, 32),
        (4097, 4096, 4095, 8192),
    ] {
        let f = finalize_layout(n, a, l).unwrap();
        assert_eq!(f.occupied_extent(), n);
        assert_eq!(f.trailing_padding(), pad);
        assert_eq!(f.layout().layout(), Layout { size, alignment: a });
        assert_eq!(f.stride(), size);
        f.layout().check_target(l).unwrap();
    }
    assert!(ValidatedLayout::try_from(Layout {
        size: 0,
        alignment: 1 << 63
    })
    .is_ok());
    assert_eq!(
        ValidatedLayout::try_from(Layout {
            size: 5,
            alignment: 4
        }),
        Err(LayoutError::InvalidFinalizedLayout {
            size: 5,
            alignment: 4
        })
    );
    assert!(ValidatedLayout::try_from(Layout {
        size: 0,
        alignment: 0
    })
    .is_err());
    let validated = ValidatedLayout::try_from(Layout {
        size: 8,
        alignment: 8,
    })
    .unwrap();
    let mut detached = validated.layout();
    detached.alignment = 0;
    assert!(ValidatedLayout::try_from(detached).is_err());
    assert_eq!(validated.alignment(), 8);
}
#[test]
fn generated_alignment_20000() {
    const SEED: u64 = 0x702a11;
    let mut rng = Rng(SEED);
    let mut stats = Stats::new("alignment", SEED);
    for i in 0..20_000 {
        let x = rng.next();
        let a = 1u64 << (rng.next() % 64);
        let (n, a) = match i % 10 {
            0 => (x % 10000, 1),
            1 => (x % 10000, 1 << (x % 17)),
            2 => (0, a),
            3 => (x, 0),
            4 => (x, 3),
            5 => (x, 1),
            6 => ((1 << 63) + 1, 1 << 63),
            7 => (x, a),
            8 => (u64::MAX, 2),
            _ => (a.saturating_sub(1), a),
        };
        let result = checked_align_up(n, a);
        compare(&result, align_ref(n, a).map(|x| x.0));
        if valid_alignment(a) {
            let wider = u128::from(n).div_ceil(u128::from(a)) * u128::from(a);
            assert_eq!(
                checked_padding(n, a).unwrap(),
                (wider - u128::from(n)) as u64
            );
        }
        if let Ok(value) = result {
            assert!(value >= n && value % a == 0);
            assert!(value < a || value - a < n);
            assert_eq!(value - n, checked_padding(n, a).unwrap());
        }
        stats.observe(&result);
    }
    stats.finish();
}
#[test]
fn generated_finalization_20000() {
    const SEED: u64 = 0x702f11;
    let mut rng = Rng(SEED);
    let mut stats = Stats::new("finalization", SEED);
    for i in 0..20_000 {
        let (t, l) = profile((i / 10) % 4);
        let x = rng.next();
        let (n, a) = match i % 10 {
            0 => (x % 32, 1 << (x % 5)),
            1 => (0, 16),
            2 => (l.object, 1),
            3 => (l.object + 1, 1),
            4 => (l.size.saturating_add(1), 1),
            5 => (x, 0),
            6 => (x, 3),
            7 => (0, 8192),
            8 => (u64::MAX, 2),
            _ => (x, 1 << (rng.next() % 13)),
        };
        let r = finalize_layout(n, a, t.layout_limits());
        compare(
            &r.as_ref()
                .map(|f| (f.layout().size(), f.trailing_padding()))
                .map_err(Clone::clone),
            finalize_ref(n, a, l),
        );
        if let Ok(f) = &r {
            assert!(f.layout().size() >= n && f.layout().size() % a == 0);
            assert!(f.trailing_padding() < a);
            assert_eq!(f.stride(), f.layout().size());
            assert!(f.layout().size() <= l.size && f.layout().size() <= l.object);
        }
        stats.observe(&r);
    }
    stats.finish();
}
