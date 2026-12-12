use crate::source::{Source, Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Lexical,
    Syntax,
    Semantic,
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub phase: Phase,
    pub span: Span,
    pub message: String,
}

impl Diagnostic {
    pub fn new(phase: Phase, span: Span, message: impl Into<String>) -> Self {
        Self {
            phase,
            span,
            message: message.into(),
        }
    }
    pub fn render(&self, source: &Source) -> String {
        // Clamp external spans too: rendering a diagnostic must not panic.
        let mut start = self.span.start.min(source.text.len());
        while !source.text.is_char_boundary(start) {
            start -= 1;
        }
        let prefix = &source.text[..start];
        let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
        let line_start = prefix.rfind('\n').map_or(0, |n| n + 1);
        let line_end = source.text[start..]
            .find('\n')
            .map_or(source.text.len(), |n| start + n);
        let column = source.text[line_start..start].chars().count() + 1;
        let mut end = self.span.end.min(line_end).max(start);
        while !source.text.is_char_boundary(end) {
            end -= 1;
        }
        let width = source.text[start..end].chars().count().max(1);
        let indent: String = source.text[line_start..start]
            .chars()
            .map(|c| if c == '\t' { '\t' } else { ' ' })
            .collect();
        format!(
            "error ({:?}): {}\n --> {}:{line}:{column}\n  |\n{line} | {}\n  | {indent}{}\n",
            self.phase,
            self.message,
            source.name,
            source.text[line_start..line_end].trim_end_matches('\r'),
            "^".repeat(width)
        )
    }
}
