use super::*;
use crate::representation::storage::{checked_storage_range, StorageRange};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryStep {
    Field(String),
    Position(usize),
    Element(u64),
}
#[derive(Debug)]
pub struct QueryResult<'a> {
    pub node: &'a RepresentationNode,
    pub range: StorageRange,
}
impl Analysis {
    pub fn query(&self, path: &[QueryStep]) -> Result<QueryResult<'_>> {
        if path.len() > self.limits.depth {
            return Err(Cause::InvalidPath {
                reason: "path depth",
                index: path.len(),
            }
            .into());
        }
        let mut index = self.root;
        let mut offset = 0;
        let mut work = 0;
        for (position, step) in path.iter().enumerate() {
            let result = (|| -> Result<(usize, u64)> {
                work += 1;
                if work > self.limits.work {
                    return Err(Cause::Work(self.limits.work).into());
                }
                let current = &self.nodes[index];
                let (child, local) = match (current.representation(), step) {
                    (Representation::Struct { placement, fields }, QueryStep::Field(name)) => {
                        let mut found = None;
                        for (i, f) in fields.iter().enumerate() {
                            work += 1;
                            if work > self.limits.work {
                                return Err(Cause::Work(self.limits.work).into());
                            }
                            if f.name() == Some(name) {
                                found = Some(i);
                                break;
                            }
                        }
                        let i = found.ok_or_else(|| {
                            AggregateError::from(Cause::UnknownField(name.clone()))
                        })?;
                        (
                            resolver::field_child(&fields[i]),
                            placement.field(i)?.offset(),
                        )
                    }
                    (
                        Representation::Struct { placement, fields }
                        | Representation::Tuple { placement, fields },
                        QueryStep::Position(i),
                    ) => {
                        let f = fields.get(*i).ok_or_else(|| {
                            AggregateError::from(Cause::InvalidPath {
                                reason: if matches!(
                                    current.representation(),
                                    Representation::Struct { .. }
                                ) {
                                    "struct position"
                                } else {
                                    "tuple position"
                                },
                                index: *i,
                            })
                        })?;
                        (resolver::field_child(f), placement.field(*i)?.offset())
                    }
                    (Representation::Array { storage, element }, QueryStep::Element(i)) => {
                        (*element, storage.element_offset(*i)?)
                    }
                    _ => {
                        return Err(Cause::InvalidPath {
                            reason: "unsupported query category",
                            index: position,
                        }
                        .into())
                    }
                };
                checked_storage_range(
                    current.layout().size(),
                    local,
                    self.nodes[child].layout().size(),
                )?;
                let total = add(offset, local, "nested offset")?;
                checked_storage_range(
                    self.root().layout().size(),
                    total,
                    self.nodes[child].layout().size(),
                )?;
                Ok((child, total))
            })()
            .map_err(|e| e.at(Dependency::Query(position), self.limits.diagnostic_path))?;
            (index, offset) = result;
        }
        Ok(QueryResult {
            node: &self.nodes[index],
            range: checked_storage_range(
                self.root().layout().size(),
                offset,
                self.nodes[index].layout().size(),
            )?,
        })
    }
}
