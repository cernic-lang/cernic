mod common;
use cernic_lab::representation::encoding::{decode, encode, interpret_signed, ByteOrder};
use cernic_lab::representation::validity::*;
use cernic_lab::representation::{capability, Capability, CapabilityResult, Error};
use cernic_lab::Primitive;
use common::*;

fn exhaustive_integer(p: Primitive, limit: u64, signed: bool) {
    let ty = canonical(p);
    let t = &profiles()[0];
    let mut candidates = 0;
    for bits in 0..limit {
        assert_eq!(validate(&ty, t, RawRepresentation::Bits(bits)), Ok(()));
        if signed {
            let expected = if bits < limit / 2 {
                i128::from(bits)
            } else {
                i128::from(bits) - i128::from(limit)
            };
            assert_eq!(
                interpret_signed(&ty, t, RawRepresentation::Bits(bits)),
                Ok(expected)
            );
        }
        candidates += 1;
    }
    assert_eq!(candidates, limit);
    println!("EXHAUSTIVE domain={p:?} candidates={candidates} valid={candidates}");
}
#[test]
fn exhaustive_u8_256() {
    exhaustive_integer(Primitive::U8, 256, false);
}
#[test]
fn exhaustive_i8_256() {
    exhaustive_integer(Primitive::I8, 256, true);
}
#[test]
fn exhaustive_u16_65536() {
    exhaustive_integer(Primitive::U16, 65536, false);
}
#[test]
fn exhaustive_i16_65536() {
    exhaustive_integer(Primitive::I16, 65536, true);
}

#[test]
fn exhaustive_bool_256_exactly_two_valid() {
    let ty = canonical(Primitive::Bool);
    let t = &profiles()[0];
    let mut valid = 0;
    let mut candidates = 0;
    for bits in 0..256 {
        let result = validate(&ty, t, RawRepresentation::Bits(bits));
        if bits < 2 {
            assert!(result.is_ok());
            valid += 1;
        } else {
            assert_eq!(
                result,
                Err(Error::InvalidPrimitiveRepresentation(Primitive::Bool))
            );
        }
        candidates += 1;
        for target in profiles() {
            for order in [ByteOrder::Native, ByteOrder::Little, ByteOrder::Big] {
                let raw = RawRepresentation::Bits(bits);
                assert_eq!(encode(&ty, &target, raw, order).is_ok(), bits < 2);
                let decoded = decode(&ty, &target, &[bits as u8], order);
                if bits < 2 {
                    assert_eq!(decoded, Ok(raw));
                } else {
                    assert_eq!(
                        decoded,
                        Err(Error::InvalidPrimitiveRepresentation(Primitive::Bool))
                    );
                }
            }
        }
    }
    assert_eq!(candidates, 256);
    assert_eq!(valid, 2);
    println!("EXHAUSTIVE domain=Bool candidates={candidates} valid={valid}");
}

#[test]
fn exhaustive_unicode_1114112_exactly_1112064_valid() {
    let ty = canonical(Primitive::Char);
    let t = &profiles()[0];
    let mut valid = 0;
    let mut candidates = 0;
    for bits in 0..=0x10ffff {
        let result = validate(&ty, t, RawRepresentation::Bits(bits));
        // Independent standard-library scalar oracle; no display/assignment filtering.
        let expected = char::from_u32(bits as u32).is_some();
        assert_eq!(result.is_ok(), expected, "scalar {bits:x}");
        if expected {
            valid += 1;
        }
        candidates += 1;
    }
    assert_eq!(candidates, 1_114_112);
    assert_eq!(valid, 1_112_064);
    println!("EXHAUSTIVE domain=Unicode candidates={candidates} valid={valid}");
}

#[test]
fn compact_descriptors_restricted_boundaries_and_widths() {
    let t = &profiles()[0];
    assert_eq!(
        validity(&canonical(Primitive::U64), t),
        Ok(Validity::AllBits { width: 64 })
    );
    assert_eq!(
        validity(&canonical(Primitive::Bool), t),
        Ok(Validity::InclusiveRange {
            width: 8,
            min: 0,
            max: 1
        })
    );
    assert_eq!(
        validity(&canonical(Primitive::Char), t),
        Ok(Validity::RangeWithExclusions {
            width: 32,
            min: 0,
            max: 0x10ffff,
            excluded: &[(0xd800, 0xdfff)]
        })
    );
    for p in [Primitive::I8, Primitive::U8, Primitive::Bool] {
        assert!(matches!(
            validate(&canonical(p), t, RawRepresentation::Bits(256)),
            Err(Error::WidthExceeded { width: 8, .. })
        ));
    }
    for (p, width) in [
        (Primitive::I16, 16),
        (Primitive::U16, 16),
        (Primitive::I32, 32),
        (Primitive::U32, 32),
        (Primitive::F32, 32),
        (Primitive::Char, 32),
    ] {
        assert!(matches!(
            validate(&canonical(p), t, RawRepresentation::Bits(1u64 << width)),
            Err(Error::WidthExceeded { .. })
        ));
    }
    for p in [Primitive::I64, Primitive::U64, Primitive::F64] {
        assert!(validate(&canonical(p), t, RawRepresentation::Bits(u64::MAX)).is_ok());
    }
    for target in profiles() {
        let ty = canonical(Primitive::Char);
        for bits in [
            0, 0xd7ff, 0xe000, 0xfdd0, 0xfdef, 0xfffe, 0xffff, 0x1fffe, 0x10fffe, 0x10ffff,
        ] {
            assert!(validate(&ty, &target, RawRepresentation::Bits(bits)).is_ok());
        }
        for bits in [
            0xd800,
            0xdbff,
            0xdc00,
            0xdfff,
            0x110000,
            u64::from(u32::MAX),
        ] {
            assert_eq!(
                validate(&ty, &target, RawRepresentation::Bits(bits)),
                Err(Error::InvalidPrimitiveRepresentation(Primitive::Char))
            );
        }
        for p in [Primitive::Isize, Primitive::Usize] {
            let result = validate(
                &canonical(p),
                &target,
                RawRepresentation::Bits(0x1_0000_0000),
            );
            assert_eq!(result.is_ok(), target.platform_bits() == 64);
        }
    }
}

#[test]
fn unit_never_forms_zero_and_independent_capabilities() {
    use Primitive::*;
    for t in profiles() {
        assert_eq!(validity(&canonical(Unit), &t), Ok(Validity::UniqueEmpty));
        assert_eq!(validity(&canonical(Never), &t), Ok(Validity::Uninhabited));
        assert!(validate(&canonical(Unit), &t, RawRepresentation::Empty).is_ok());
        assert_eq!(
            validate(&canonical(Unit), &t, RawRepresentation::Bits(0)),
            Err(Error::IncorrectRepresentationForm(Unit))
        );
        for raw in [
            RawRepresentation::Empty,
            RawRepresentation::Bits(0),
            RawRepresentation::Bits(u64::MAX),
        ] {
            assert_eq!(
                validate(&canonical(Never), &t, raw),
                Err(Error::InvalidPrimitiveRepresentation(Never))
            );
        }
        for p in ALL {
            let ty = canonical(p);
            if p == Never {
                assert!(matches!(
                    capability(&ty, &t, Capability::Copy),
                    CapabilityResult::Deferred { .. }
                ));
                assert_eq!(
                    capability(&ty, &t, Capability::ZeroRepresentation),
                    CapabilityResult::Established(false)
                );
                assert_eq!(
                    capability(&ty, &t, Capability::ArbitraryBitPattern),
                    CapabilityResult::Established(false)
                );
                continue;
            }
            assert_eq!(
                capability(&ty, &t, Capability::Copy),
                CapabilityResult::Established(true)
            );
            assert_eq!(
                capability(&ty, &t, Capability::ZeroRepresentation),
                CapabilityResult::Established(true)
            );
            assert_eq!(
                capability(&ty, &t, Capability::ArbitraryBitPattern),
                CapabilityResult::Established(!matches!(p, Bool | Char))
            );
            let zero = if p == Unit {
                RawRepresentation::Empty
            } else {
                RawRepresentation::Bits(0)
            };
            assert!(validate(&ty, &t, zero).is_ok());
            for order in [ByteOrder::Native, ByteOrder::Little, ByteOrder::Big] {
                assert_eq!(
                    decode(&ty, &t, &encode(&ty, &t, zero, order).unwrap(), order),
                    Ok(zero)
                );
            }
            if p != Unit {
                assert_eq!(
                    validate(&ty, &t, RawRepresentation::Empty),
                    Err(Error::IncorrectRepresentationForm(p))
                );
            }
        }
    }
}
