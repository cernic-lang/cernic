mod support00705;
use cernic_lab::representation::{aggregate::*, pointer::*, provenance::*, target::*};
use cernic_lab::{PointerKind::*, Primitive::*, *};
use support00705::*;

#[test]
fn generated_identity_substitution_10000() {
    const SEED: u64 = 0x705001;
    let mut rng = Rng(SEED);
    let mut counts = Counts::default();
    let c = context();
    let r = registry(&c);
    let t = target();
    for _ in 0..10000 {
        let mode = rng.next() % 8;
        let kind =
            [ReadReference, MutableReference, RawRead, RawMutable][(rng.next() % 4) as usize];
        let base = if rng.next() & 1 == 0 {
            Type::Alias("Byte".into())
        } else {
            Type::Primitive(U8)
        };
        let mut ty = pointer(kind, base);
        for _ in 0..rng.next() % 5 {
            ty = Type::SequenceView {
                kind: ViewKind::Read,
                element: Box::new(ty),
            };
        }
        let actual = match mode {
            0 => c
                .canonicalize(&pointer(kind, nominal("Generic", vec![])))
                .is_ok(),
            1 => c
                .canonicalize_with_limits(
                    &ty,
                    Limits {
                        max_depth: 0,
                        max_nodes: 1,
                    },
                )
                .is_ok(),
            2 => Resolver::new(
                &r,
                &t,
                PlacementPolicy::DeclarationOrder,
                AnalysisLimits {
                    substitution: 1,
                    ..Default::default()
                },
            )
            .unwrap()
            .analyze(&nominal("Generic", vec![ty]))
            .is_ok(),
            _ => {
                let normalized = c.canonicalize(&ty).unwrap();
                assert_eq!(normalized, c.canonicalize(&ty).unwrap());
                let a = resolver(&r, &t, SumPolicy::Explicit)
                    .analyze(&nominal("Generic", vec![ty]))
                    .unwrap();
                assert_eq!(a.root().layout().size(), 8);
                assert!(c
                    .identical(
                        &pointer(kind, Type::Alias("Byte".into())),
                        &pointer(kind, Type::Primitive(U8))
                    )
                    .unwrap());
                true
            }
        };
        assert_eq!(actual, mode >= 3);
        counts.observe(actual);
    }
    counts.mixed();
    counts.report("generated_identity", SEED);
}
#[test]
fn generated_target_config_10000() {
    const SEED: u64 = 0x705002;
    let mut rng = Rng(SEED);
    let mut counts = Counts::default();
    for _ in 0..10000 {
        let wide = rng.next() & 1 == 0;
        let mut cfg = if wide {
            CompleteTargetConfig::lab_wide64()
        } else {
            [
                TargetConfig::lab_le32(),
                TargetConfig::lab_le64(),
                TargetConfig::lab_be64(),
            ][(rng.next() % 3) as usize]
                .clone()
                .validate()
                .unwrap()
                .complete_configuration()
        };
        cfg.storage.max_object_extent = 1024 + (rng.next() % 1024);
        cfg.storage.max_alignment = 256;
        let mode = rng.next() % 10;
        match mode {
            0 => cfg.pointers.data.alignment = 0,
            1 => cfg.pointers.data.alignment = 3,
            2 => cfg.pointers.address_bits = 65,
            3 => cfg.storage.max_object_extent = 4,
            4 => cfg.pointers.function.size = 0,
            5 => cfg.pointers.address_bits = 0,
            _ => {}
        }
        let expected = mode >= 6;
        let data = cfg.pointers.data;
        let function = cfg.pointers.function;
        let saved = cfg.clone();
        let actual = cfg.validate();
        assert_eq!(actual.is_ok(), expected);
        if let Ok(t) = actual {
            assert_eq!(t.complete_configuration(), saved);
            assert_eq!(t.complete_configuration().validate().unwrap(), t);
            assert_eq!(pointer_layout(&t, RawRead).unwrap().size(), data.size);
            assert_eq!(
                function_pointer_layout(&t).unwrap().alignment(),
                function.alignment
            );
        }
        counts.observe(expected);
    }
    counts.mixed();
    counts.report("generated_targets", SEED);
}
#[test]
fn generated_recursive_indirection_10000() {
    const SEED: u64 = 0x705003;
    let mut rng = Rng(SEED);
    let mut counts = Counts::default();
    let c = context();
    let r = registry(&c);
    for _ in 0..10000 {
        let mode = rng.next() % 8;
        let t = if rng.next() & 1 == 0 {
            CompleteTargetConfig::lab_wide64().validate().unwrap()
        } else {
            target()
        };
        let size = if t.pointer_configuration().data.size == 16 {
            16
        } else {
            8
        };
        let n = rng.next() % 17;
        let ty = match mode {
            0 => nominal("Node", vec![]),
            1 => nominal("Mutual", vec![]),
            2 => nominal("Mixed", vec![]),
            3 => pointer(RawRead, nominal("Bad", vec![])),
            4 => nominal("Bad", vec![]),
            5 => pointer(RawRead, nominal("missing", vec![])),
            6 => nominal("Opt", vec![pointer(RawRead, nominal("Bad", vec![]))]),
            _ => nominal("Opt", vec![nominal("Bad", vec![])]),
        };
        let result = resolver(&r, &t, SumPolicy::Explicit).analyze(&Type::Array(Box::new(ty), n));
        let expected = matches!(mode, 0 | 1 | 2 | 3 | 6);
        assert_eq!(result.is_ok(), expected);
        if let Ok(a) = result {
            assert_eq!(
                a.root().layout().size(),
                n * size * if mode == 6 { 2 } else { 1 }
            );
        }
        counts.observe(expected);
    }
    counts.mixed();
    counts.report("generated_indirection", SEED);
}
#[test]
fn generated_storage_histories_20000() {
    const SEED: u64 = 0x705004;
    let mut rng = Rng(SEED);
    let mut stats = HistoryStats::default();
    for i in 0..20000 {
        let ops = if i % 2 == 0 {
            let mut ops = vec![0];
            for _ in 0..rng.next() % 8 {
                ops.push(if rng.next() & 1 == 0 { 3 } else { 5 });
            }
            ops.extend([1, 2, 4, 5]);
            ops
        } else {
            (0..(1 + rng.next() % 24))
                .map(|_| (rng.next() % 9) as u8)
                .collect()
        };
        history(&ops, &mut stats);
    }
    assert_eq!(stats.histories, 20000);
    assert!(stats.all_success >= 2000 && stats.histories - stats.all_success >= 2000);
    assert!(stats.cross > 0 && stats.reuse > 0 && stats.expired > 0);
    stats.report("generated_histories", SEED);
}
// Sign/magnitude oracle, independently implemented without the production helpers.
fn mathematical(stride: u64, delta: i128, address: u64, bits: u8) -> Option<u64> {
    let magnitude = delta.unsigned_abs().checked_mul(u128::from(stride))?;
    let signed_bound = if delta < 0 {
        1u128 << 127
    } else {
        (1u128 << 127) - 1
    };
    if magnitude > signed_bound {
        return None;
    }
    let n = if delta < 0 {
        u128::from(address).checked_sub(magnitude)?
    } else {
        u128::from(address).checked_add(magnitude)?
    };
    if n >= (1u128 << bits) {
        None
    } else {
        Some(n as u64)
    }
}
#[test]
fn generated_checked_arithmetic_20000() {
    const SEED: u64 = 0x705005;
    let mut rng = Rng(SEED);
    let mut counts = Counts::default();
    for _ in 0..20000 {
        let bits = if rng.next() & 1 == 0 { 32 } else { 64 };
        let max = if bits == 32 {
            u64::from(u32::MAX)
        } else {
            u64::MAX
        };
        let a = [0, 1, max, max - 1, rng.next() & max][(rng.next() % 5) as usize];
        let stride = [0, 1, 2, 8, u64::MAX][(rng.next() % 5) as usize];
        let d = [
            0,
            1,
            -1,
            i128::MIN,
            i128::MAX,
            i128::from((rng.next() % 2048) as i64 - 1024),
        ][(rng.next() % 6) as usize];
        let expected = mathematical(stride, d, a, bits);
        let actual = checked_displacement(stride, d).and_then(|d| checked_address_add(a, d, bits));
        assert_eq!(actual.as_ref().ok().copied(), expected);
        counts.observe(expected.is_some());
    }
    counts.mixed();
    counts.report("generated_arithmetic", SEED);
}
#[test]
fn generated_restricted_derivation_20000() {
    const SEED: u64 = 0x705006;
    let mut rng = Rng(SEED);
    let mut counts = Counts::default();
    for _ in 0..20000 {
        let mut u = universe();
        let id = u.establish(64, 128, 8, Origin::Internal).unwrap();
        let root = u
            .pointer(&id, 64, RawMutable, Restriction::Mutable)
            .unwrap();
        let low = 64 + rng.next() % 32;
        let high = low + rng.next() % 64;
        let p = u
            .derive(
                &root,
                Range::new(low.into(), high.into()).unwrap(),
                low,
                Restriction::Read,
            )
            .unwrap();
        let mode = rng.next() % 6;
        let x = if mode == 0 { low - 1 } else { low };
        let y = if mode == 1 { high + 1 } else { high };
        let requested = if mode == 2 {
            Restriction::Mutable
        } else {
            Restriction::Read
        };
        if mode == 3 {
            u.end(&id).unwrap();
        }
        let old = u.storage_record(&id).unwrap().clone();
        let result = u.derive(&p, Range::new(x.into(), y.into()).unwrap(), x, requested);
        let expected = mode >= 4;
        assert_eq!(result.is_ok(), expected);
        assert_eq!(u.storage_record(&id).unwrap(), &old);
        if let Ok(q) = result {
            let Relationship::Storage { id: qid, permitted } = q.relationship() else {
                panic!()
            };
            assert_eq!(qid, &id);
            assert!(permitted.start() >= u128::from(low) && permitted.end() <= u128::from(high));
        }
        counts.observe(expected);
    }
    counts.mixed();
    counts.report("generated_derivation", SEED);
}
#[test]
fn generated_logical_sequences_10000() {
    const SEED: u64 = 0x705007;
    let mut rng = Rng(SEED);
    let mut counts = Counts::default();
    for _ in 0..10000 {
        let mut u = universe();
        let id = u.establish(64, 4096, 16, Origin::Internal).unwrap();
        let p = u.pointer(&id, 64, RawRead, Restriction::Read).unwrap();
        let stride = [0, 1, 2, 4, 8, 16][(rng.next() % 6) as usize];
        let count = rng.next() % 65;
        let s = u.establish_sequence(&p, layout(stride, 1), count).unwrap();
        let position = if rng.next() & 1 == 0 {
            rng.next() % (count + 1)
        } else {
            count + 1 + rng.next() % 5
        };
        let result = u.move_elements(&s, position.into());
        let expected = position <= count;
        assert_eq!(result.is_ok(), expected);
        if let Ok(q) = result {
            assert_eq!(q.address(), 64 + stride * position);
            assert_eq!(u.distance(&s, &q).unwrap(), i128::from(position));
            assert_eq!(u.distance(&q, &s).unwrap(), -i128::from(position));
            let other = u.establish_sequence(&p, layout(stride, 1), count).unwrap();
            assert_eq!(u.distance(&other, &q).unwrap_err().code(), "LAB007-E061");
        }
        counts.observe(expected);
    }
    counts.mixed();
    counts.report("generated_sequences", SEED);
}
#[test]
fn generated_pointer_niches_10000() {
    const SEED: u64 = 0x705008;
    let mut rng = Rng(SEED);
    let mut counts = Counts::default();
    let c = context();
    let r = registry(&c);
    let mut strategies = [0u64; 7];
    for _ in 0..10000 {
        let mode = (rng.next() % 7) as usize;
        let mut cfg = target().complete_configuration();
        let null = if rng.next() & 1 == 0 { 0 } else { 255 };
        cfg.pointers.encoding = Some(WordEncoding { null });
        let kind = if mode == 2 { RawRead } else { ReadReference };
        let p = pointer(kind, Type::Primitive(U32));
        let mut policy = SumPolicy::NicheAware;
        let ty = match mode {
            0 => nominal("Opt", vec![p]),
            1 => {
                policy = SumPolicy::Explicit;
                nominal("Opt", vec![p])
            }
            2 => nominal("Opt", vec![p]),
            3 => nominal("Opt", vec![nominal("Opt", vec![p])]),
            4 => nominal("One", vec![p]),
            5 => {
                cfg = CompleteTargetConfig::lab_wide64();
                p
            }
            _ => {
                cfg.storage.max_object_extent = 8;
                policy = SumPolicy::Explicit;
                nominal("Opt", vec![p])
            }
        };
        let t = cfg.validate().unwrap();
        let a = resolver(&r, &t, policy).analyze(&ty);
        strategies[mode] += 1;
        if mode == 6 {
            assert!(a.is_err());
            counts.observe(false);
            continue;
        }
        let a = a.unwrap();
        let encoding = if let Representation::Sum(s) = a.root().representation() {
            Some(s.encoding())
        } else {
            None
        };
        match mode {
            0 => {
                assert!(matches!(
                    encoding,
                    Some(SumEncoding::Niche {
                        remaining: NicheEvidence::PointerNull {
                            available: false,
                            ..
                        },
                        ..
                    })
                ));
                assert_eq!(a.root().layout().size(), 8);
                assert_eq!(
                    a.interpret(&EncodingInput {
                        scalar: Some(null),
                        ..Default::default()
                    })
                    .unwrap()
                    .variants,
                    vec![0]
                );
            }
            1 => assert!(matches!(
                encoding,
                Some(SumEncoding::Explicit {
                    fallback: false,
                    ..
                })
            )),
            2 | 3 => {
                assert!(matches!(
                    encoding,
                    Some(SumEncoding::Explicit { fallback: true, .. })
                ));
                assert_eq!(a.root().layout().size(), 16);
            }
            4 => assert!(matches!(encoding, Some(SumEncoding::Single { .. }))),
            5 => {
                assert_eq!(
                    a.interpret(&EncodingInput {
                        scalar: Some(64),
                        ..Default::default()
                    })
                    .unwrap_err()
                    .code(),
                    "LAB007-E063"
                );
                counts.observe(false);
                continue;
            }
            _ => unreachable!(),
        }
        counts.observe(true);
    }
    counts.mixed();
    counts.report("generated_niches", SEED);
    println!("LAB00705_NICHES {{\"cases\":10000,\"pointer_niche\":{},\"explicit_baseline\":{},\"fallback_unavailable\":{},\"fallback_exhausted\":{},\"single\":{},\"unsupported_interpretation\":{},\"representation_failure\":{}}}",strategies[0],strategies[1],strategies[2],strategies[3],strategies[4],strategies[5],strategies[6]);
}
#[test]
fn generated_conversion_prerequisites_10000() {
    const SEED: u64 = 0x705009;
    let mut rng = Rng(SEED);
    let mut counts = Counts::default();
    for _ in 0..10000 {
        let mut u = universe();
        let id = u
            .establish(
                64,
                128,
                16,
                if rng.next() & 1 == 0 {
                    Origin::Internal
                } else {
                    Origin::TrustedExternal
                },
            )
            .unwrap();
        let p = u.pointer(&id, 64, RawRead, Restriction::Read).unwrap();
        let mode = rng.next() % 6;
        let q = match mode {
            0 => u.address_only(64, RawRead).unwrap(),
            1 => u.derive_with_address(&p, 65).unwrap(),
            2 => {
                u.end(&id).unwrap();
                p.clone()
            }
            3 => u.derive_with_address(&p, 192).unwrap(),
            _ => u
                .derive_with_address(&p, 64 + 8 * (rng.next() % 16))
                .unwrap(),
        };
        let result = u.numerical_prerequisites(&q, layout(8, 8));
        assert_eq!(result.is_ok(), mode >= 4);
        if let Ok(e) = result {
            assert!(e.unverified_obligations().contains(&"initialization"));
            assert!(e.unverified_obligations().contains(&"write authorization"));
        }
        counts.observe(mode >= 4);
    }
    counts.mixed();
    counts.report("generated_conversion", SEED);
}
