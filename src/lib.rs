//! The initial Cernic source frontend. Checking never executes source code.
pub mod aggregate;
pub mod ast;
pub mod backend;
mod binding_analysis;
mod cleanup;
pub mod const_eval;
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
pub mod ir;
pub mod ir_validation;
pub mod lexer;
mod loan_analysis;
pub mod lowering;
mod name_resolution;
mod named_constants;
pub mod parser;
pub mod semantic;
pub mod source;

pub fn check(source: &source::Source) -> Result<semantic::CheckedProgram, diagnostics::Diagnostic> {
    let checked = semantic::check(parser::parse(&source.text)?)?;
    let raw = lowering::lower_raw(&checked).map_err(|e| {
        diagnostics::Diagnostic::new(
            diagnostics::Phase::Semantic,
            source::Span::new(0, 0),
            format!("compiler implementation error: {e}"),
        )
    })?;
    for function in &raw.functions {
        let facts = binding_analysis::analyze(function, None)?;
        loan_analysis::analyze(&raw, function, &facts)?;
    }
    Ok(checked)
}
