//! The initial Cernic source frontend. Checking never executes source code.
pub mod ast;
pub mod backend;
pub mod diagnostics;
pub mod ir;
pub mod ir_validation;
pub mod lexer;
pub mod lowering;
pub mod parser;
pub mod semantic;
pub mod source;

pub fn check(source: &source::Source) -> Result<semantic::CheckedProgram, diagnostics::Diagnostic> {
    semantic::check(parser::parse(&source.text)?)
}
