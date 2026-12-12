mod layout_support;
use cernic_lab::representation::{arithmetic::*, layout::*, storage::*};
use layout_support::*;

#[test]
fn repetition_boundaries_counts_and_error_precedence() {
    let (t, _) = profile(0);
    let l = t.layout_limits();
    for (size, count, code) in [
        (0, 0, None),
        (0, 0xffffffff, None),
        (0, 0x100000000, Some("LAB007-E016")),
        (1, 0x7fffffff, None),
        (1, 0x80000000, Some("LAB007-E015")),
        (8, 300000000, Some("LAB007-E015")),
        (8, 600000000, Some("LAB007-E014")),
    ] {
        let result = repeat_raw_layout(
            Layout {
                size,
                alignment: if size == 8 { 8 } else { 1 },
            },
            count,
            l,
        );
        assert_eq!(result.as_ref().err().map(LayoutError::code), code);
        if let Ok(r) = result {
            assert_eq!(r.count(), count);
            assert_eq!(r.extent(), size * count);
        }
    }
    assert_eq!(
        repeat_raw_layout(
            Layout {
                size: 8,
                alignment: 8
            },
            u64::MAX,
            profile(1).0.layout_limits()
        )
        .unwrap_err(),
        LayoutError::ArithmeticOverflow {
            operation: ArithmeticOperation::RepeatExtent,
            left: 8,
            right: u64::MAX
        }
    );
    // Each earlier stage wins despite simultaneous later problems.
    for (raw, count, code) in [
        (
            Layout {
                size: 3,
                alignment: 0,
            },
            u64::MAX,
            "LAB007-E003",
        ),
        (
            Layout {
                size: 3,
                alignment: 2,
            },
            u64::MAX,
            "LAB007-E012",
        ),
        (
            Layout {
                size: 0,
                alignment: 8192,
            },
            u64::MAX,
            "LAB007-E011",
        ),
        (
            Layout {
                size: 0x100000000,
                alignment: 1,
            },
            u64::MAX,
            "LAB007-E014",
        ),
        (
            Layout {
                size: 0x80000000,
                alignment: 1,
            },
            u64::MAX,
            "LAB007-E015",
        ),
        (
            Layout {
                size: 8,
                alignment: 8,
            },
            u64::MAX,
            "LAB007-E016",
        ),
    ] {
        assert_eq!(repeat_raw_layout(raw, count, l).unwrap_err().code(), code);
    }
    assert!(repeat_raw_layout(
        Layout {
            size: 0x80000000,
            alignment: 1
        },
        0,
        l
    )
    .is_err());
}
#[test]
fn bounded_offsets_zero_counts_and_zero_sized_alignment() {
    let (t, _) = profile(1);
    let l = t.layout_limits();
    for (size, a) in [(8, 8), (0, 16)] {
        let r = repeat_raw_layout(Layout { size, alignment: a }, 4, l).unwrap();
        assert_eq!(r.count(), 4);
        assert_eq!(r.extent(), size * 4);
        assert_eq!(r.alignment(), a);
        for index in 0..4 {
            assert_eq!(r.element_offset(index), Ok(index * size));
            assert_eq!(r.element_offset(index).unwrap() % a, 0);
        }
        for index in [4, 5, u64::MAX] {
            assert_eq!(
                r.element_offset(index),
                Err(LayoutError::ElementIndexOutOfBounds { index, count: 4 })
            );
        }
        let empty = repeat_raw_layout(Layout { size, alignment: a }, 0, l).unwrap();
        assert_eq!(empty.extent(), 0);
        assert_eq!(empty.alignment(), a);
        assert!(empty.element_offset(0).is_err());
    }
}
#[test]
fn half_open_range_fixtures_and_overflow_safe_rejection() {
    for (extent, offset, length, good) in [
        (32, 24, 8, true),
        (32, 32, 0, true),
        (32, 32, 1, false),
        (32, 33, 0, false),
        (0, 0, 0, true),
        (u64::MAX, u64::MAX, 0, true),
        (u64::MAX, u64::MAX, 1, false),
        (u64::MAX, 1, u64::MAX, false),
    ] {
        let r = checked_storage_range(extent, offset, length);
        if good {
            let range = r.unwrap();
            assert_eq!(range.start(), offset);
            assert_eq!(range.end(), offset + length);
            assert_eq!(range.length(), length);
            assert_eq!(range.is_empty(), length == 0);
        } else {
            assert_eq!(
                r,
                Err(LayoutError::StorageRangeOutOfBounds {
                    extent,
                    offset,
                    length
                })
            );
        }
    }
}
#[test]
fn diagnostic_codes_and_context_are_distinct() {
    let examples = [
        (
            LayoutError::InvalidAlignment { alignment: 3 },
            "LAB007-E003",
        ),
        (
            LayoutError::UnsupportedTargetAlignment {
                alignment: 8192,
                maximum: 4096,
            },
            "LAB007-E011",
        ),
        (
            LayoutError::InvalidFinalizedLayout {
                size: 3,
                alignment: 2,
            },
            "LAB007-E012",
        ),
        (
            LayoutError::ArithmeticOverflow {
                operation: ArithmeticOperation::RepeatExtent,
                left: 8,
                right: u64::MAX,
            },
            "LAB007-E013",
        ),
        (
            LayoutError::TargetSizeExceeded {
                size: 1 << 32,
                maximum: 0xffffffff,
            },
            "LAB007-E014",
        ),
        (
            LayoutError::ObjectExtentExceeded {
                extent: 1 << 31,
                maximum: 0x7fffffff,
            },
            "LAB007-E015",
        ),
        (
            LayoutError::LogicalCountExceeded {
                count: 1 << 32,
                maximum: 0xffffffff,
            },
            "LAB007-E016",
        ),
        (
            LayoutError::StorageRangeOutOfBounds {
                extent: 32,
                offset: 32,
                length: 1,
            },
            "LAB007-E017",
        ),
        (
            LayoutError::ElementIndexOutOfBounds { index: 4, count: 4 },
            "LAB007-E018",
        ),
        (
            LayoutError::InconsistentLimits {
                reason: LimitIssue::InvalidMaximumAlignment,
                requested: 0,
                bound: 0xffffffff,
            },
            "LAB007-E019",
        ),
    ];
    for (error, code) in examples {
        assert_eq!(error.code(), code);
        assert!(error.to_string().contains(code));
    }
}
#[test]
fn generated_repeated_storage_20000() {
    const SEED: u64 = 0x702be1;
    let mut rng = Rng(SEED);
    let mut stats = Stats::new("repetition", SEED);
    for i in 0..20_000 {
        let (t, l) = profile((i / 10) % 4);
        let x = rng.next();
        let (size, a, count) = match i % 10 {
            0 => (8, 8, x % 8),
            1 => (0, 16, l.size),
            2 => (0, 16, if l.size < u64::MAX { l.size + 1 } else { 0 }),
            3 => (3, 2, x),
            4 => (8, 0, x),
            5 => (0, 8192, x),
            6 => (l.object + 1, 1, 0),
            7 => (8, 8, l.size),
            8 => (8, 8, l.object / 8 + 1),
            _ => (1, 1, l.size),
        };
        let r = repeat_raw_layout(Layout { size, alignment: a }, count, t.layout_limits());
        compare(
            &r.as_ref()
                .map(RepeatedStorage::extent)
                .map_err(Clone::clone),
            repeat_ref(size, a, count, l),
        );
        if let Ok(r) = &r {
            assert_eq!(r.count(), count);
            assert_eq!(r.alignment(), a);
            assert_eq!(r.element().stride(), size);
            if count > 0 {
                let index = count - 1;
                let expected = u128::from(index) * u128::from(size);
                assert_eq!(r.element_offset(index), Ok(expected as u64));
                assert_eq!(r.element_offset(index).unwrap() % a, 0);
            }
            assert!(r.element_offset(count).is_err());
        }
        stats.observe(&r);
    }
    stats.finish();
}
#[test]
fn generated_storage_ranges_20000() {
    const SEED: u64 = 0x702a6e;
    let mut rng = Rng(SEED);
    let mut stats = Stats::new("ranges", SEED);
    for i in 0..20_000 {
        let x = rng.next();
        let small = x % 1024;
        let off = rng.next() % (small + 1);
        let (extent, offset, length) = match i % 8 {
            0 => (small, off, rng.next() % (small - off + 1)),
            1 => (small, small, 0),
            2 => (0, 0, 0),
            3 => (small, small + 1, 0),
            4 => (small, small, 1),
            5 => (x, rng.next(), rng.next()),
            6 => (u64::MAX, u64::MAX, 1),
            _ => (u64::MAX, x, u64::MAX - x),
        };
        let end = u128::from(offset) + u128::from(length);
        let expected = if u128::from(offset) <= u128::from(extent) && end <= u128::from(extent) {
            Ok((offset, end as u64))
        } else {
            Err("LAB007-E017")
        };
        let r = checked_storage_range(extent, offset, length);
        compare(
            &r.as_ref()
                .map(|v| (v.start(), v.end()))
                .map_err(Clone::clone),
            expected,
        );
        if let Ok(v) = &r {
            assert_eq!(v.length(), length);
            assert!(v.end() <= extent);
        }
        stats.observe(&r);
    }
    stats.finish();
}
#[test]
fn generated_bounded_offsets_20000() {
    const SEED: u64 = 0x7020ff;
    let mut rng = Rng(SEED);
    let mut stats = Stats::new("offsets", SEED);
    for i in 0..20_000 {
        let (t, l) = profile((i / 10) % 4);
        let (size, a) = match i % 3 {
            0 => (0, 16),
            1 => (8, 8),
            _ => (16, 16),
        };
        let count = if i % 10 == 0 {
            0
        } else if size == 0 && i % 10 == 1 {
            l.size
        } else {
            rng.next() % ((l.object / 16).min(8) + 1)
        };
        let r = repeat_raw_layout(Layout { size, alignment: a }, count, t.layout_limits()).unwrap();
        let index = match i % 5 {
            0 => 0,
            1 => count.saturating_sub(1),
            2 => count,
            3 => u64::MAX,
            _ => {
                if count == 0 {
                    0
                } else {
                    rng.next() % count
                }
            }
        };
        let expected = if index < count {
            Ok((u128::from(index) * u128::from(size)) as u64)
        } else {
            Err("LAB007-E018")
        };
        let result = r.element_offset(index);
        compare(&result, expected);
        if let Ok(offset) = result {
            assert_eq!(offset % a, 0);
            assert!(u128::from(offset) + u128::from(size) <= u128::from(r.extent()));
        }
        stats.observe(&result);
    }
    stats.finish();
}
