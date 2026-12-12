//! Borrowed, immutable canonical inspection. No public node constructors.
use crate::{
    CanonicalArgument, CanonicalNode, CanonicalType, DeclId, IntegerConstant, PointerKind,
    Primitive, ViewKind,
};

#[derive(Clone, Copy, Debug)]
pub struct TypeRef<'a>(&'a CanonicalNode);
#[derive(Clone, Copy, Debug)]
pub struct Elements<'a>(&'a [CanonicalNode]);
impl<'a> Elements<'a> {
    pub fn iter(self) -> impl ExactSizeIterator<Item = TypeRef<'a>> {
        self.0.iter().map(TypeRef)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Arguments<'a>(&'a [CanonicalArgument]);
impl<'a> Arguments<'a> {
    pub fn iter(self) -> impl ExactSizeIterator<Item = ArgumentRef<'a>> {
        self.0.iter().map(|a| match a {
            CanonicalArgument::Type(t) => ArgumentRef::Type(TypeRef(t)),
            CanonicalArgument::Const(c) => ArgumentRef::Const(c),
        })
    }
    pub fn get(self, index: usize) -> Option<ArgumentRef<'a>> {
        self.iter().nth(index)
    }
}
#[derive(Clone, Copy, Debug)]
pub enum ArgumentRef<'a> {
    Type(TypeRef<'a>),
    Const(&'a IntegerConstant),
}
#[derive(Clone, Copy, Debug)]
pub enum TypeView<'a> {
    Pointer {
        kind: PointerKind,
        referent: TypeRef<'a>,
    },
    SequenceView {
        kind: ViewKind,
        element: TypeRef<'a>,
    },
    Primitive(Primitive),
    Nominal(&'a DeclId, Arguments<'a>),
    Tuple(Elements<'a>),
    Array(TypeRef<'a>, u64),
}
impl CanonicalType {
    pub fn inspect(&self) -> TypeRef<'_> {
        TypeRef(&self.0)
    }
}
impl<'a> TypeRef<'a> {
    pub fn view(self) -> TypeView<'a> {
        match self.0 {
            CanonicalNode::Pointer { kind, referent } => TypeView::Pointer {
                kind: *kind,
                referent: TypeRef(referent),
            },
            CanonicalNode::SequenceView { kind, element } => TypeView::SequenceView {
                kind: *kind,
                element: TypeRef(element),
            },
            CanonicalNode::Primitive(p) => TypeView::Primitive(*p),
            CanonicalNode::Nominal(d, a) => TypeView::Nominal(d, Arguments(a)),
            CanonicalNode::Tuple(e) => TypeView::Tuple(Elements(e)),
            CanonicalNode::Array(e, n) => TypeView::Array(TypeRef(e), *n),
        }
    }
}
