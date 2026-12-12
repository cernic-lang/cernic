#![allow(dead_code)]
use cernic_lab::representation::{
    arithmetic::LayoutError,
    target::{StorageLimitsConfig, Target, TargetConfig},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub struct ModelLimits {
    pub size: u64,
    pub object: u64,
    pub alignment: u64,
}
pub fn profile(i: usize) -> (Target, ModelLimits) {
    match i % 4 {
        0 => (
            TargetConfig::lab_le32().validate().unwrap(),
            ModelLimits {
                size: 0xffffffff,
                object: 0x7fffffff,
                alignment: 4096,
            },
        ),
        1 => (
            TargetConfig::lab_le64().validate().unwrap(),
            ModelLimits {
                size: u64::MAX,
                object: 0x7fffffffffffffff,
                alignment: 4096,
            },
        ),
        2 => (
            TargetConfig::lab_be64().validate().unwrap(),
            ModelLimits {
                size: u64::MAX,
                object: 0x7fffffffffffffff,
                alignment: 4096,
            },
        ),
        _ => (
            TargetConfig::lab_le64()
                .validate()
                .unwrap()
                .with_storage_limits(StorageLimitsConfig {
                    max_object_extent: 64,
                    max_alignment: 16,
                })
                .unwrap(),
            ModelLimits {
                size: u64::MAX,
                object: 64,
                alignment: 16,
            },
        ),
    }
}
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}
pub struct Stats {
    domain: &'static str,
    seed: u64,
    cases: u64,
    ok: u64,
    errors: BTreeMap<&'static str, u64>,
}
impl Stats {
    pub fn new(domain: &'static str, seed: u64) -> Self {
        Self {
            domain,
            seed,
            cases: 0,
            ok: 0,
            errors: BTreeMap::new(),
        }
    }
    pub fn observe<T>(&mut self, r: &Result<T, LayoutError>) {
        self.cases += 1;
        match r {
            Ok(_) => self.ok += 1,
            Err(e) => *self.errors.entry(e.code()).or_default() += 1,
        }
    }
    pub fn finish(&self) {
        assert_eq!(self.cases, 20_000);
        assert!(self.ok >= 3_000, "insufficient successful cases");
        assert!(self.cases - self.ok >= 1_000, "insufficient failing cases");
        println!(
            "STATS domain={} seed={} cases={} ok={} errors={:?}",
            self.domain, self.seed, self.cases, self.ok, self.errors
        );
    }
}
pub fn valid_alignment(a: u64) -> bool {
    a != 0 && a.count_ones() == 1
}
pub fn align_ref(n: u64, a: u64) -> Result<(u64, u64), &'static str> {
    if !valid_alignment(a) {
        return Err("LAB007-E003");
    }
    let rounded = u128::from(n).div_ceil(u128::from(a)) * u128::from(a);
    if rounded > u128::from(u64::MAX) {
        Err("LAB007-E013")
    } else {
        Ok((rounded as u64, (rounded - u128::from(n)) as u64))
    }
}
pub fn finalize_ref(n: u64, a: u64, l: ModelLimits) -> Result<(u64, u64), &'static str> {
    if !valid_alignment(a) {
        return Err("LAB007-E003");
    }
    if a > l.alignment {
        return Err("LAB007-E011");
    }
    let (size, pad) = align_ref(n, a)?;
    if size > l.size {
        return Err("LAB007-E014");
    }
    if size > l.object {
        return Err("LAB007-E015");
    }
    Ok((size, pad))
}
pub fn repeat_ref(size: u64, a: u64, count: u64, l: ModelLimits) -> Result<u64, &'static str> {
    if !valid_alignment(a) {
        return Err("LAB007-E003");
    }
    // Independent quotient/product oracle; implementation uses is_multiple_of.
    if (size / a) * a != size {
        return Err("LAB007-E012");
    }
    if a > l.alignment {
        return Err("LAB007-E011");
    }
    if size > l.size {
        return Err("LAB007-E014");
    }
    if size > l.object {
        return Err("LAB007-E015");
    }
    if count > l.size {
        return Err("LAB007-E016");
    }
    let extent = u128::from(size) * u128::from(count);
    if extent > u128::from(u64::MAX) {
        return Err("LAB007-E013");
    }
    if extent > u128::from(l.size) {
        return Err("LAB007-E014");
    }
    if extent > u128::from(l.object) {
        return Err("LAB007-E015");
    }
    Ok(extent as u64)
}
pub fn compare<T: std::fmt::Debug + PartialEq>(
    actual: &Result<T, LayoutError>,
    expected: Result<T, &'static str>,
) {
    match (actual, expected) {
        (Ok(a), Ok(b)) => assert_eq!(*a, b),
        (Err(a), Err(b)) => assert_eq!(a.code(), b),
        _ => panic!("model disagreement: actual={actual:?}"),
    }
}
