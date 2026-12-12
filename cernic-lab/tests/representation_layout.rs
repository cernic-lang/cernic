mod common;
use cernic_lab::representation::encoding::*;
use cernic_lab::representation::validity::*;
use cernic_lab::representation::{capability, layout::*, Capability, CapabilityResult, Error};
use cernic_lab::*;
use common::*;

#[test]
fn fixed_layouts_platform_widths_and_alignment_differences() {
    use Primitive::*;
    for (index, t) in profiles().iter().enumerate() {
        for (p, size, alignment) in [
            (I8, 1, 1),
            (U8, 1, 1),
            (I16, 2, 2),
            (U16, 2, 2),
            (I32, 4, 4),
            (U32, 4, 4),
            (I64, 8, if index == 1 { 4 } else { 8 }),
            (U64, 8, if index == 1 { 4 } else { 8 }),
            (F32, 4, 4),
            (F64, 8, if index == 1 { 4 } else { 8 }),
            (Bool, 1, 1),
            (Char, 4, 4),
            (Unit, 0, 1),
        ] {
            assert_eq!(layout(&canonical(p), t), Ok(Layout { size, alignment }));
        }
        for p in [Isize, Usize] {
            let size = if index == 1 { 4 } else { 8 };
            assert_eq!(
                layout(&canonical(p), t),
                Ok(Layout {
                    size,
                    alignment: size
                })
            );
        }
        assert_eq!(
            layout(&canonical(Never), t),
            Err(Error::DeferredLayout(Never))
        );
        assert_eq!(
            layout(&canonical(Never), t).unwrap_err().code(),
            "LAB007-E005"
        );
    }
}

#[test]
fn aliases_share_primitive_queries_without_changing_identity() {
    for p in ALL {
        let mut c = Context::default();
        c.declare("A".into(), Declaration::Alias(Type::Primitive(p)))
            .unwrap();
        c.declare("B".into(), Declaration::Alias(Type::Alias("A".into())))
            .unwrap();
        let alias = c.canonicalize(&Type::Alias("B".into())).unwrap();
        let direct = canonical(p);
        assert_eq!(alias.primitive(), Some(p));
        assert_eq!(alias, direct);
        for t in profiles() {
            assert_eq!(layout(&alias, &t), layout(&direct, &t));
            assert_eq!(validity(&alias, &t), validity(&direct, &t));
            let zero = if p == Primitive::Unit {
                RawRepresentation::Empty
            } else {
                RawRepresentation::Bits(0)
            };
            assert_eq!(validate(&alias, &t, zero), validate(&direct, &t, zero));
            assert_eq!(
                encode(&alias, &t, zero, ByteOrder::Native),
                encode(&direct, &t, zero, ByteOrder::Native)
            );
            for cap in [
                Capability::Copy,
                Capability::ArbitraryBitPattern,
                Capability::ZeroRepresentation,
            ] {
                assert_eq!(capability(&alias, &t, cap), capability(&direct, &t, cap));
            }
        }
    }
}

#[test]
fn nominal_and_aggregate_queries_are_unsupported_not_negative_proofs() {
    let mut c = Context::default();
    c.declare(
        "Wrapper".into(),
        Declaration::Nominal { parameters: vec![] },
    )
    .unwrap();
    let wrapper = Type::Nominal("Wrapper".into(), vec![]);
    assert!(!c
        .identical(&wrapper, &Type::Primitive(Primitive::U32))
        .unwrap());
    for input in [
        wrapper,
        Type::Tuple(vec![]),
        Type::Tuple(vec![Type::Primitive(Primitive::U32)]),
        Type::Array(Box::new(Type::Primitive(Primitive::U8)), 4),
    ] {
        let ty = c.canonicalize(&input).unwrap();
        assert_eq!(ty.primitive(), None);
        for t in profiles() {
            assert_eq!(layout(&ty, &t), Err(Error::UnsupportedTypeAnalysis));
            assert_eq!(validity(&ty, &t), Err(Error::UnsupportedTypeAnalysis));
            assert_eq!(
                validate(&ty, &t, RawRepresentation::Bits(0)),
                Err(Error::UnsupportedTypeAnalysis)
            );
            assert_eq!(
                encode(&ty, &t, RawRepresentation::Bits(0), ByteOrder::Native),
                Err(Error::UnsupportedTypeAnalysis)
            );
            assert_eq!(
                decode(&ty, &t, &[], ByteOrder::Native),
                Err(Error::UnsupportedTypeAnalysis)
            );
            assert_eq!(
                classify_float(&ty, &t, RawRepresentation::Bits(0)),
                Err(Error::UnsupportedTypeAnalysis)
            );
            assert_eq!(
                interpret_signed(&ty, &t, RawRepresentation::Bits(0)),
                Err(Error::UnsupportedTypeAnalysis)
            );
            for cap in [
                Capability::Copy,
                Capability::ArbitraryBitPattern,
                Capability::ZeroRepresentation,
            ] {
                assert!(matches!(
                    capability(&ty, &t, cap),
                    CapabilityResult::Unsupported { .. }
                ));
            }
        }
    }
}

#[test]
fn scalar_number_storage_does_not_collapse_char_or_platform_identity() {
    let character = canonical(Primitive::Char);
    let integer = canonical(Primitive::U32);
    assert_ne!(character, integer);
    for t in profiles() {
        assert_eq!(layout(&character, &t), layout(&integer, &t));
    }
    assert_ne!(canonical(Primitive::Usize), canonical(Primitive::U64));
    assert_ne!(canonical(Primitive::Isize), canonical(Primitive::I32));
}
