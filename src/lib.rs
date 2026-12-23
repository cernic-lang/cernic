//! The initial Cernic source frontend. Checking never executes source code.
pub mod advanced_ir;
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
mod enum_resources;
pub mod enums;
pub mod indexed;
pub mod integer;
pub mod ir;
pub mod ir_validation;
pub mod lexer;
mod loan_analysis;
pub mod lowering;
mod match_ir;
mod name_resolution;
mod named_constants;
mod native_layout;
pub mod parser;
pub mod patterns;
pub mod semantic;
pub mod source;
pub mod static_data;

pub fn check(source: &source::Source) -> Result<semantic::CheckedProgram, diagnostics::Diagnostic> {
    let checked = semantic::check(parser::parse(&source.text)?)?;
    let (raw, mut budget) =
        lowering::lower_raw(&checked).map_err(lowering::LoweringError::diagnostic)?;
    let shapes = aggregate::validate_graph(raw.types()).map_err(|(_, message)| {
        diagnostics::Diagnostic::new(
            diagnostics::Phase::Semantic,
            source::Span::new(0, 0),
            message,
        )
    })?;
    enum_resources::validate(&raw, &shapes, &checked.capabilities).map_err(|(span, message)| {
        diagnostics::Diagnostic::new(diagnostics::Phase::Semantic, span, message)
    })?;
    for function in &raw.functions {
        advanced_ir::validate(function, raw.types(), &checked.capabilities).map_err(|message| {
            diagnostics::Diagnostic::new(diagnostics::Phase::Semantic, function.span, message)
        })?;
        indexed::validate(function, raw.types()).map_err(|message| {
            diagnostics::Diagnostic::new(diagnostics::Phase::Semantic, function.span, message)
        })?;
        let facts = binding_analysis::analyze(function, None)?;
        cleanup::reserve(function, &checked.capabilities, &facts, &mut budget)
            .map_err(lowering::LoweringError::diagnostic)?;
        loan_analysis::analyze(&raw, function, &facts, &checked.capabilities)?;
    }
    Ok(checked)
}
