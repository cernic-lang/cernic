mod common;
use cernic_lab::representation::encoding::*;
use cernic_lab::representation::validity::*;
use cernic_lab::representation::{target::Endianness, Error};
use cernic_lab::Primitive;
use common::*;

const ORDERS: [ByteOrder; 3] = [ByteOrder::Native, ByteOrder::Little, ByteOrder::Big];

#[test]
fn independently_specified_byte_fixtures() {
    use ByteOrder::*;
    use Primitive::*;
    let fixtures: &[(Primitive, RawRepresentation, ByteOrder, &[u8])] = &[
        (U8, RawRepresentation::Bits(255), Big, &[255]),
        (U8, RawRepresentation::Bits(255), Little, &[255]),
        (U16, RawRepresentation::Bits(0x1234), Big, &[0x12, 0x34]),
        (U16, RawRepresentation::Bits(0x1234), Little, &[0x34, 0x12]),
        (
            U32,
            RawRepresentation::Bits(0x12345678),
            Big,
            &[0x12, 0x34, 0x56, 0x78],
        ),
        (
            U32,
            RawRepresentation::Bits(0x12345678),
            Little,
            &[0x78, 0x56, 0x34, 0x12],
        ),
        (
            F32,
            RawRepresentation::Bits(0x3f800000),
            Big,
            &[0x3f, 0x80, 0, 0],
        ),
        (
            F32,
            RawRepresentation::Bits(0x80000000),
            Little,
            &[0, 0, 0, 0x80],
        ),
        (
            Char,
            RawRepresentation::Bits(0x1f600),
            Big,
            &[0, 1, 0xf6, 0],
        ),
        (
            Char,
            RawRepresentation::Bits(0x1f600),
            Little,
            &[0, 0xf6, 1, 0],
        ),
        (Bool, RawRepresentation::Bits(1), Big, &[1]),
        (Bool, RawRepresentation::Bits(1), Little, &[1]),
        (Bool, RawRepresentation::Bits(0), Big, &[0]),
        (Unit, RawRepresentation::Empty, Little, &[]),
        (Unit, RawRepresentation::Empty, Big, &[]),
        (
            U64,
            RawRepresentation::Bits(0x0123456789abcdef),
            Big,
            &[1, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef],
        ),
        (
            U64,
            RawRepresentation::Bits(0x0123456789abcdef),
            Little,
            &[0xef, 0xcd, 0xab, 0x89, 0x67, 0x45, 0x23, 1],
        ),
        (
            I64,
            RawRepresentation::Bits(0x8000000000000000),
            Big,
            &[0x80, 0, 0, 0, 0, 0, 0, 0],
        ),
        (
            F64,
            RawRepresentation::Bits(0x3ff0000000000000),
            Big,
            &[0x3f, 0xf0, 0, 0, 0, 0, 0, 0],
        ),
        (
            F64,
            RawRepresentation::Bits(0x8000000000000000),
            Little,
            &[0, 0, 0, 0, 0, 0, 0, 0x80],
        ),
        (
            F64,
            RawRepresentation::Bits(1),
            Big,
            &[0, 0, 0, 0, 0, 0, 0, 1],
        ),
        (
            F64,
            RawRepresentation::Bits(0x7ff0000000000000),
            Big,
            &[0x7f, 0xf0, 0, 0, 0, 0, 0, 0],
        ),
        (
            F32,
            RawRepresentation::Bits(0x7fc12345),
            Big,
            &[0x7f, 0xc1, 0x23, 0x45],
        ),
        (
            F32,
            RawRepresentation::Bits(0x7f812345),
            Little,
            &[0x45, 0x23, 0x81, 0x7f],
        ),
        (
            F64,
            RawRepresentation::Bits(0x7ff8123456789abc),
            Big,
            &[0x7f, 0xf8, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc],
        ),
        (
            F64,
            RawRepresentation::Bits(0xfff0123456789abc),
            Little,
            &[0xbc, 0x9a, 0x78, 0x56, 0x34, 0x12, 0xf0, 0xff],
        ),
    ];
    for t in profiles() {
        for &(p, raw, order, bytes) in fixtures {
            let ty = canonical(p);
            assert_eq!(encode(&ty, &t, raw, order).unwrap(), bytes);
            assert_eq!(decode(&ty, &t, bytes, order).unwrap(), raw);
            let is_native = matches!(
                (order, t.endianness()),
                (Little, Endianness::Little) | (Big, Endianness::Big)
            );
            if is_native {
                assert_eq!(encode(&ty, &t, raw, Native).unwrap(), bytes);
                assert_eq!(decode(&ty, &t, bytes, Native).unwrap(), raw);
            }
        }
    }
}

#[test]
fn float_classification_field_boundaries_and_payload_roundtrips() {
    use FloatKind::*;
    // Independent hex fixtures for both ends of exponent/fraction transitions.
    let f32_cases = [
        (0, Zero),
        (1, Subnormal),
        (0x007fffff, Subnormal),
        (0x00800000, Normal),
        (0x3f800000, Normal),
        (0x7f7fffff, Normal),
        (0x7f800000, Infinity),
        (0x7f800001, SignalingNaN),
        (0x7fbfffff, SignalingNaN),
        (0x7fc00000, QuietNaN),
        (0x7fffffff, QuietNaN),
        (0x7fc12345, QuietNaN),
    ];
    let f64_cases = [
        (0, Zero),
        (1, Subnormal),
        (0x000fffffffffffff, Subnormal),
        (0x0010000000000000, Normal),
        (0x3ff0000000000000, Normal),
        (0x7fefffffffffffff, Normal),
        (0x7ff0000000000000, Infinity),
        (0x7ff0000000000001, SignalingNaN),
        (0x7ff7ffffffffffff, SignalingNaN),
        (0x7ff8000000000000, QuietNaN),
        (0x7fffffffffffffff, QuietNaN),
        (0x7ff8123456789abc, QuietNaN),
    ];
    for (p, sign, cases) in [
        (Primitive::F32, 0x80000000, &f32_cases),
        (Primitive::F64, 0x8000000000000000, &f64_cases),
    ] {
        let ty = canonical(p);
        for t in profiles() {
            for &(bits, kind) in cases {
                for negative in [false, true] {
                    let raw = RawRepresentation::Bits(bits | if negative { sign } else { 0 });
                    assert_eq!(
                        classify_float(&ty, &t, raw),
                        Ok(FloatClassification { negative, kind })
                    );
                    assert!(validate(&ty, &t, raw).is_ok());
                    for order in ORDERS {
                        let bytes = encode(&ty, &t, raw, order).unwrap();
                        assert_eq!(decode(&ty, &t, &bytes, order).unwrap(), raw);
                    }
                }
            }
        }
    }
}

#[test]
fn signed_integer_boundaries_and_roundtrips() {
    use Primitive::*;
    for t in profiles() {
        for (p, width) in [
            (I8, 8),
            (I16, 16),
            (I32, 32),
            (I64, 64),
            (Isize, t.platform_bits()),
        ] {
            let ty = canonical(p);
            let sign = 1u64 << (width - 1);
            let max_bits = if width == 64 {
                u64::MAX
            } else {
                (1u64 << width) - 1
            };
            for (bits, expected) in [
                (0, 0),
                (sign - 1, (1i128 << (width - 1)) - 1),
                (sign, -(1i128 << (width - 1))),
                (max_bits, -1),
            ] {
                let raw = RawRepresentation::Bits(bits);
                assert_eq!(interpret_signed(&ty, &t, raw), Ok(expected));
                for order in ORDERS {
                    assert_eq!(
                        decode(&ty, &t, &encode(&ty, &t, raw, order).unwrap(), order),
                        Ok(raw)
                    );
                }
            }
        }
    }
}

#[test]
fn invalid_representations_lengths_forms_and_operations_are_distinct() {
    use Primitive::*;
    for t in profiles() {
        for (p, size) in [
            (U8, 1),
            (I16, 2),
            (U32, 4),
            (U64, 8),
            (F32, 4),
            (F64, 8),
            (Bool, 1),
            (Char, 4),
            (Unit, 0),
            (Usize, usize::from(t.platform_bits() / 8)),
        ] {
            let ty = canonical(p);
            for len in [size + 1, 9] {
                let err = decode(&ty, &t, &vec![0; len], ByteOrder::Native).unwrap_err();
                assert_eq!(
                    err,
                    Error::IncorrectByteLength {
                        expected: size as u64,
                        actual: len
                    }
                );
                assert_eq!(err.code(), "LAB007-E007");
            }
            if size > 0 {
                assert!(matches!(
                    decode(&ty, &t, &vec![0; size - 1], ByteOrder::Big),
                    Err(Error::IncorrectByteLength { .. })
                ));
            }
            let wrong = if p == Unit {
                RawRepresentation::Bits(0)
            } else {
                RawRepresentation::Empty
            };
            let err = encode(&ty, &t, wrong, ByteOrder::Native).unwrap_err();
            assert_eq!(err, Error::IncorrectRepresentationForm(p));
            assert_eq!(err.code(), "LAB007-E009");
        }
        for order in ORDERS {
            assert_eq!(
                decode(&canonical(Bool), &t, &[2], order),
                Err(Error::InvalidPrimitiveRepresentation(Bool))
            );
            assert!(encode(&canonical(Bool), &t, RawRepresentation::Bits(2), order).is_err());
            assert_eq!(
                decode(&canonical(Never), &t, &[], order),
                Err(Error::InvalidPrimitiveRepresentation(Never))
            );
            assert_eq!(
                decode(&canonical(Never), &t, &[0; 8], order),
                Err(Error::InvalidPrimitiveRepresentation(Never))
            );
            assert_eq!(
                encode(&canonical(Never), &t, RawRepresentation::Empty, order),
                Err(Error::InvalidPrimitiveRepresentation(Never))
            );
            assert!(encode(&canonical(Never), &t, RawRepresentation::Bits(0), order).is_err());
            assert_eq!(
                decode(&canonical(Unit), &t, &[], order),
                Ok(RawRepresentation::Empty)
            );
        }
        assert_eq!(
            decode(&canonical(Char), &t, &[0, 0, 0xd8, 0], ByteOrder::Big),
            Err(Error::InvalidPrimitiveRepresentation(Char))
        );
        assert_eq!(
            decode(&canonical(Char), &t, &[0, 0x11, 0, 0], ByteOrder::Big),
            Err(Error::InvalidPrimitiveRepresentation(Char))
        );
        let width = encode(
            &canonical(F32),
            &t,
            RawRepresentation::Bits(1u64 << 32),
            ByteOrder::Big,
        )
        .unwrap_err();
        assert_eq!(width.code(), "LAB007-E006");
        let invalid = encode(
            &canonical(Bool),
            &t,
            RawRepresentation::Bits(2),
            ByteOrder::Big,
        )
        .unwrap_err();
        assert_eq!(invalid.code(), "LAB007-E008");
        for p in [U32, Bool, Char, Unit, Never] {
            assert!(matches!(
                interpret_signed(&canonical(p), &t, RawRepresentation::Bits(0)),
                Err(Error::UnsupportedOperation {
                    operation: "interpret_signed",
                    ..
                })
            ));
            let e = classify_float(&canonical(p), &t, RawRepresentation::Bits(0)).unwrap_err();
            assert!(matches!(
                e,
                Error::UnsupportedOperation {
                    operation: "classify_float",
                    ..
                }
            ));
            assert_eq!(e.code(), "LAB007-E010");
            assert!(e.to_string().contains("LAB007-E010"));
        }
    }
    assert_eq!(Error::UnsupportedTypeAnalysis.code(), "LAB007-E004");
}

fn next_xorshift64(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn generated_patterns_10000_per_width_all_profiles_and_orders() {
    use Primitive::*;
    let mut candidates = 0u64;
    let mut attempts = 0u64;
    let mut successful_roundtrips = 0u64;
    let mut invalid_chars = 0u64;
    for (width, seed) in [(32, 0x4c41423030373031u64), (64, 0x4c41423030373064u64)] {
        let mut state = seed;
        let mut samples = 0;
        for _ in 0..10_000 {
            let random = next_xorshift64(&mut state);
            let bits = if width == 32 {
                random & 0xffffffff
            } else {
                random
            };
            samples += 1;
            candidates += 1;
            for t in profiles() {
                let mut types = if width == 32 {
                    vec![U32, I32, F32, Char]
                } else {
                    vec![U64, I64, F64]
                };
                if u32::from(t.platform_bits()) == width {
                    types.extend([Isize, Usize]);
                }
                for p in types {
                    attempts += 1;
                    let ty = canonical(p);
                    let raw = RawRepresentation::Bits(bits);
                    let valid = p != Char || char::from_u32(bits as u32).is_some();
                    assert_eq!(validate(&ty, &t, raw).is_ok(), valid);
                    if !valid {
                        invalid_chars += 1;
                    }
                    for order in ORDERS {
                        let encoded = encode(&ty, &t, raw, order);
                        if valid {
                            let bytes = encoded.unwrap();
                            assert_eq!(decode(&ty, &t, &bytes, order), Ok(raw));
                            successful_roundtrips += 1;
                        } else {
                            assert_eq!(encoded, Err(Error::InvalidPrimitiveRepresentation(Char)));
                            // Independently form four bytes for invalid-char decoder coverage.
                            let big = matches!(order, ByteOrder::Big)
                                || (order == ByteOrder::Native
                                    && t.endianness() == Endianness::Big);
                            let shifts = if big { [24, 16, 8, 0] } else { [0, 8, 16, 24] };
                            let bytes = shifts.map(|shift| ((bits >> shift) & 255) as u8);
                            assert_eq!(
                                decode(&ty, &t, &bytes, order),
                                Err(Error::InvalidPrimitiveRepresentation(Char))
                            );
                        }
                    }
                }
            }
        }
        assert_eq!(samples, 10_000);
    }
    assert_eq!(candidates, 20_000);
    assert_eq!(attempts, 270_000);
    assert_eq!(successful_roundtrips, (attempts - invalid_chars) * 3);
    println!("xorshift64 shifts=(13,7,17); seeds=0x4c41423030373031,0x4c41423030373064; samples32=10000; samples64=10000; scalar_profile_attempts={attempts}; invalid_char_attempts={invalid_chars}; successful_roundtrips={successful_roundtrips}");
}
