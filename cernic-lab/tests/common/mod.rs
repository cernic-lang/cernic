#![allow(dead_code)]
use cernic_lab::representation::target::{Target, TargetConfig};
use cernic_lab::{CanonicalType, Context, Primitive, Type};

pub const ALL: [Primitive; 16] = [
    Primitive::I8,
    Primitive::I16,
    Primitive::I32,
    Primitive::I64,
    Primitive::U8,
    Primitive::U16,
    Primitive::U32,
    Primitive::U64,
    Primitive::Isize,
    Primitive::Usize,
    Primitive::F32,
    Primitive::F64,
    Primitive::Bool,
    Primitive::Char,
    Primitive::Unit,
    Primitive::Never,
];
pub fn canonical(p: Primitive) -> CanonicalType {
    Context::default()
        .canonicalize(&Type::Primitive(p))
        .unwrap()
}
pub fn profiles() -> [Target; 3] {
    [
        TargetConfig::lab_le64().validate().unwrap(),
        TargetConfig::lab_le32().validate().unwrap(),
        TargetConfig::lab_be64().validate().unwrap(),
    ]
}
