mod layout_support;
use cernic_lab::representation::{arithmetic::*, layout::*, target::*};
use cernic_lab::{Context, Primitive, Type};
use layout_support::*;

#[test]
fn target_limit_profiles_and_custom_configuration_invariants() {
    for i in 0..4 {
        let (t, l) = profile(i);
        assert_eq!(
            (
                t.layout_limits().max_size(),
                t.layout_limits().max_object_extent(),
                t.layout_limits().max_alignment()
            ),
            (l.size, l.object, l.alignment)
        );
    }
    let (t, _) = profile(0);
    for (config, reason) in [
        (
            StorageLimitsConfig {
                max_object_extent: 8,
                max_alignment: 0,
            },
            LimitIssue::InvalidMaximumAlignment,
        ),
        (
            StorageLimitsConfig {
                max_object_extent: 8,
                max_alignment: 3,
            },
            LimitIssue::InvalidMaximumAlignment,
        ),
        (
            StorageLimitsConfig {
                max_object_extent: 8,
                max_alignment: 1 << 32,
            },
            LimitIssue::AlignmentExceedsSize,
        ),
        (
            StorageLimitsConfig {
                max_object_extent: 1 << 32,
                max_alignment: 8,
            },
            LimitIssue::ObjectExceedsSize,
        ),
        (
            StorageLimitsConfig {
                max_object_extent: 8,
                max_alignment: 2,
            },
            LimitIssue::InsufficientPrimitiveAlignment,
        ),
        (
            StorageLimitsConfig {
                max_object_extent: 7,
                max_alignment: 8,
            },
            LimitIssue::InsufficientPrimitiveExtent,
        ),
    ] {
        let error = LayoutLimits::new(&t, config).unwrap_err();
        assert!(matches!(error,LayoutError::InconsistentLimits{reason:r,..} if r==reason));
        assert_eq!(error.code(), "LAB007-E019");
    }
    // LE32 needs 4 alignment; LE64 needs 8. Both need 8 bytes for fixed 64-bit scalars.
    assert!(LayoutLimits::new(
        &t,
        StorageLimitsConfig {
            max_object_extent: 8,
            max_alignment: 4
        }
    )
    .is_ok());
    assert!(LayoutLimits::new(
        &profile(1).0,
        StorageLimitsConfig {
            max_object_extent: 8,
            max_alignment: 4
        }
    )
    .is_err());
    let limits = LayoutLimits::new(
        &t,
        StorageLimitsConfig {
            max_object_extent: 0xffffffff,
            max_alignment: 1 << 31,
        },
    )
    .unwrap();
    assert_eq!(limits.max_size(), 0xffffffff);
}
#[test]
fn target_admissibility_is_rechecked_and_limit_errors_are_ordered() {
    let (small, _) = profile(0);
    let (large, _) = profile(1);
    let valid = ValidatedLayout::try_from(Layout {
        size: 1 << 32,
        alignment: 1,
    })
    .unwrap();
    assert!(valid.check_target(large.layout_limits()).is_ok());
    assert_eq!(
        valid
            .check_target(small.layout_limits())
            .unwrap_err()
            .code(),
        "LAB007-E014"
    );
    for (n, a, code) in [
        (0x7fffffff, 1, None),
        (0x7fffffff, 2, Some("LAB007-E015")),
        (0x80000000, 1, Some("LAB007-E015")),
        (0x100000000, 1, Some("LAB007-E014")),
        (0, 4096, None),
        (0, 8192, Some("LAB007-E011")),
        (u64::MAX, 2, Some("LAB007-E013")),
        (u64::MAX, 3, Some("LAB007-E003")),
        (u64::MAX, 8192, Some("LAB007-E011")),
    ] {
        let r = finalize_layout(n, a, small.layout_limits());
        assert_eq!(r.as_ref().err().map(LayoutError::code), code);
    }
    assert!(checked_align_up(100, 8192).is_ok());
    assert!(finalize_layout(100, 8192, small.layout_limits()).is_err());
    // Same platform width but stricter custom policy also requires rechecking.
    let f = finalize_layout(128, 8, large.layout_limits()).unwrap();
    assert_eq!(
        f.layout()
            .check_target(profile(3).0.layout_limits())
            .unwrap_err()
            .code(),
        "LAB007-E015"
    );
    let z = ValidatedLayout::try_from(Layout {
        size: 0,
        alignment: 32,
    })
    .unwrap();
    assert_eq!(
        z.check_target(profile(3).0.layout_limits())
            .unwrap_err()
            .code(),
        "LAB007-E011"
    );
}
#[test]
fn every_primitive_preserved_and_never_still_deferred() {
    use Primitive::*;
    for i in 0..3 {
        let (t, _) = profile(i);
        let expected = [
            (I8, 1, 1),
            (U8, 1, 1),
            (I16, 2, 2),
            (U16, 2, 2),
            (I32, 4, 4),
            (U32, 4, 4),
            (I64, 8, if i == 0 { 4 } else { 8 }),
            (U64, 8, if i == 0 { 4 } else { 8 }),
            (F32, 4, 4),
            (F64, 8, if i == 0 { 4 } else { 8 }),
            (Bool, 1, 1),
            (Char, 4, 4),
            (Unit, 0, 1),
            (
                Isize,
                if i == 0 { 4 } else { 8 },
                if i == 0 { 4 } else { 8 },
            ),
            (
                Usize,
                if i == 0 { 4 } else { 8 },
                if i == 0 { 4 } else { 8 },
            ),
        ];
        for (p, size, alignment) in expected {
            let ty = Context::default()
                .canonicalize(&Type::Primitive(p))
                .unwrap();
            let raw = layout(&ty, &t).unwrap();
            assert_eq!(raw, Layout { size, alignment });
            ValidatedLayout::try_from(raw)
                .unwrap()
                .check_target(t.layout_limits())
                .unwrap();
        }
        let never = Context::default()
            .canonicalize(&Type::Primitive(Never))
            .unwrap();
        assert_eq!(layout(&never, &t).unwrap_err().code(), "LAB007-E005");
    }
    let mut config = TargetConfig::lab_le64();
    config.alignments.int64 = 16;
    assert_eq!(config.validate().unwrap_err().code(), "LAB007-E003");
    assert_eq!(
        finalize_layout(8, 16, profile(1).0.layout_limits())
            .unwrap()
            .layout()
            .size(),
        16
    );
}
