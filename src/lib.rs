//! The initial Cernic source frontend. Checking never executes source code.
pub mod aggregate;
pub mod ast;
pub mod backend;
mod binding_analysis;
mod cleanup;
pub mod const_eval;
pub mod constant_values;
#[cfg(all(
    test,
    target_arch = "x86_64",
    any(
        all(target_os = "windows", target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
mod destruction_tests;
pub mod diagnostics;
pub mod enums;
pub mod indexed;
pub mod integer;
pub mod ir;
pub mod ir_validation;
pub mod lexer;
mod loan_analysis;
pub mod lowering;
mod name_resolution;
mod named_constants;
mod native_layout;
pub mod parser;
pub mod semantic;
pub mod source;
pub mod static_data;

pub fn check(source: &source::Source) -> Result<semantic::CheckedProgram, diagnostics::Diagnostic> {
    let checked = semantic::check(parser::parse(&source.text)?)?;
    let (raw, mut budget) =
        lowering::lower_raw(&checked).map_err(lowering::LoweringError::diagnostic)?;
    for function in &raw.functions {
        indexed::validate(function, raw.types()).map_err(|message| {
            diagnostics::Diagnostic::new(diagnostics::Phase::Semantic, function.span, message)
        })?;
        let facts = binding_analysis::analyze(function, None)?;
        cleanup::reserve(function, &checked.capabilities, &facts, &mut budget)
            .map_err(lowering::LoweringError::diagnostic)?;
        loan_analysis::analyze(&raw, function, &facts)?;
    }
    Ok(checked)
}
