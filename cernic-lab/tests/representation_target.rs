mod common;
use cernic_lab::representation::{target::*, Error};
use common::*;

#[test]
fn synthetic_profiles_have_exact_configuration() {
    for (t, width, endian, wide_alignment) in [
        (profiles()[0].clone(), 64, Endianness::Little, 8),
        (profiles()[1].clone(), 32, Endianness::Little, 4),
        (profiles()[2].clone(), 64, Endianness::Big, 8),
    ] {
        assert_eq!(t.byte_bits(), 8);
        assert_eq!(t.platform_bits(), width);
        assert_eq!(t.endianness(), endian);
        for (kind, expected) in [
            (AlignmentKind::Int16, 2),
            (AlignmentKind::Int32, 4),
            (AlignmentKind::Int64, wide_alignment),
            (AlignmentKind::Float32, 4),
            (AlignmentKind::Float64, wide_alignment),
            (AlignmentKind::Char32, 4),
            (AlignmentKind::Platform, u64::from(width / 8)),
        ] {
            assert_eq!(t.alignment(kind), expected);
        }
    }
}

#[test]
fn unsupported_target_widths_are_distinct_errors() {
    for width in [0, 1, 7, 9, 16, 64, u16::MAX] {
        let mut c = TargetConfig::lab_le64();
        c.byte_bits = width;
        let e = c.validate().unwrap_err();
        assert_eq!(e, Error::UnsupportedByteWidth(width));
        assert_eq!(e.code(), "LAB007-E001");
    }
    for width in [0, 8, 16, 31, 33, 63, 65, 128, u16::MAX] {
        let mut c = TargetConfig::lab_le64();
        c.platform_bits = width;
        let e = c.validate().unwrap_err();
        assert_eq!(e, Error::UnsupportedPlatformWidth(width));
        assert_eq!(e.code(), "LAB007-E002");
    }
}

#[test]
fn all_alignment_slots_validate_and_preserve_detached_configuration() {
    // Iterate every slot independently so a missing validation cannot hide.
    use AlignmentKind::*;
    for base in [
        TargetConfig::lab_le64(),
        TargetConfig::lab_le32(),
        TargetConfig::lab_be64(),
    ] {
        for (kind, size) in [
            (Int16, 2),
            (Int32, 4),
            (Int64, 8),
            (Float32, 4),
            (Float64, 8),
            (Char32, 4),
            (Platform, u64::from(base.platform_bits / 8)),
        ] {
            for value in [0, 3, size * 2, u64::MAX] {
                let mut c = base.clone();
                let slot = match kind {
                    Int16 => &mut c.alignments.int16,
                    Int32 => &mut c.alignments.int32,
                    Int64 => &mut c.alignments.int64,
                    Float32 => &mut c.alignments.float32,
                    Float64 => &mut c.alignments.float64,
                    Char32 => &mut c.alignments.char32,
                    Platform => &mut c.alignments.platform,
                };
                *slot = value;
                let err = c.validate().unwrap_err();
                assert_eq!(
                    err,
                    Error::InvalidAlignment {
                        kind,
                        alignment: value,
                        storage_size: size
                    }
                );
                assert_eq!(err.code(), "LAB007-E003");
            }
        }
        let target = base.clone().validate().unwrap();
        let mut copy = target.configuration();
        copy.alignments.int64 = 0;
        assert!(copy.validate().is_err());
        assert_eq!(target.configuration(), base);
    }
    // Alignment smaller than storage is supported; size/alignment equality is not assumed.
    let mut c = TargetConfig::lab_le64();
    c.alignments = Alignments {
        int16: 1,
        int32: 1,
        int64: 1,
        float32: 1,
        float64: 1,
        char32: 1,
        platform: 1,
    };
    assert!(c.validate().is_ok());
}
