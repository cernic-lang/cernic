mod support00705;
use cernic_lab::representation::{pointer::*, provenance::*};
use cernic_lab::PointerKind::*;
use support00705::*;
#[test]
fn exhaustive_address_130816() {
    let mut c = Counts::default();
    for address in 0..=255 {
        for d in -255..=255 {
            let mathematical = i128::from(address) + d;
            let result = checked_address_add(address, d, 8);
            let valid = (0..256).contains(&mathematical);
            assert_eq!(result.is_ok(), valid);
            if valid {
                assert_eq!(result.unwrap(), mathematical as u64);
            }
            c.observe(valid);
        }
    }
    assert_eq!(c.success + c.rejected, 130816);
    c.report("exhaustive_address", 0);
}
#[test]
fn exhaustive_ranges_23409() {
    let mut c = Counts::default();
    let ranges: Vec<_> = (0..=16u128)
        .flat_map(|a| (a..=16).map(move |b| (a, b)))
        .collect();
    assert_eq!(ranges.len(), 153);
    for &(a, b) in &ranges {
        for &(x, y) in &ranges {
            let expected = a <= x && y <= b;
            assert_eq!(
                Range::new(a, b)
                    .unwrap()
                    .contains(Range::new(x, y).unwrap()),
                expected
            );
            c.observe(expected);
        }
    }
    assert_eq!(c.success + c.rejected, 23409);
    c.report("exhaustive_ranges", 0);
}
#[test]
fn exhaustive_movement_30294() {
    let mut c = Counts::default();
    for stride in [0, 1, 2, 4, 8, 16] {
        for count in 0..=16 {
            let mut u = universe();
            let id = u.establish(64, 256, 16, Origin::Internal).unwrap();
            let p = u.pointer(&id, 64, RawRead, Restriction::Read).unwrap();
            let s = u.establish_sequence(&p, layout(stride, 1), count).unwrap();
            for pos in 0..=count {
                let start = u.move_elements(&s, pos.into()).unwrap();
                for delta in -16..=16 {
                    let expected = i128::from(pos) + delta;
                    let valid = 0 <= expected && expected <= i128::from(count);
                    let result = u.move_elements(&start, delta);
                    assert_eq!(result.is_ok(), valid);
                    if valid {
                        let q = result.unwrap();
                        assert_eq!(q.logical_position(), Some(expected as u64));
                        assert_eq!(q.address(), 64 + expected as u64 * stride);
                        assert_eq!(
                            u.numerical_prerequisites(&q, layout(stride, 1)).is_ok(),
                            expected < i128::from(count)
                        );
                    }
                    c.observe(valid);
                }
            }
        }
    }
    assert_eq!(c.success + c.rejected, 30294);
    c.report("exhaustive_movement", 0);
}
#[test]
fn exhaustive_distance_10710() {
    let mut c = Counts::default();
    for stride in [0, 1, 2, 4, 8, 16] {
        for count in 0..=16 {
            let mut u = universe();
            let id = u.establish(64, 256, 16, Origin::Internal).unwrap();
            let p = u.pointer(&id, 64, RawRead, Restriction::Read).unwrap();
            let s = u.establish_sequence(&p, layout(stride, 1), count).unwrap();
            for a in 0..=count {
                for b in 0..=count {
                    let x = u.move_elements(&s, a.into()).unwrap();
                    let y = u.move_elements(&s, b.into()).unwrap();
                    assert_eq!(u.distance(&x, &y).unwrap(), i128::from(b) - i128::from(a));
                    c.observe(true);
                }
            }
        }
    }
    assert_eq!(c.success, 10710);
    c.report("exhaustive_distance", 0);
}
#[test]
fn exhaustive_alignment_36864() {
    let mut c = Counts::default();
    for a in 0..4096 {
        for alignment in [1, 2, 4, 8, 16, 32, 64, 128, 256] {
            let expected = a % alignment == 0;
            assert_eq!(is_aligned(a, alignment).unwrap(), expected);
            c.observe(expected);
        }
    }
    assert_eq!(c.success + c.rejected, 36864);
    c.report("exhaustive_alignment", 0);
}
#[test]
fn exhaustive_histories_55987_operations_324726() {
    let mut stats = HistoryStats::default();
    for len in 0..=6u32 {
        for index in 0..6u64.pow(len) {
            let mut n = index;
            let mut ops = vec![];
            for _ in 0..len {
                ops.push((n % 6) as u8);
                n /= 6;
            }
            history(&ops, &mut stats);
        }
    }
    assert_eq!(stats.histories, 55987);
    assert_eq!(stats.operations, 324726);
    assert_eq!(stats.success + stats.rejected, 324726);
    stats.report("exhaustive_histories", 0);
}
