//! Mermaid diagram generation — not yet implemented.
//!
//! [`render`](super::render) refuses every Mermaid diagram with
//! [`ExportError::Unsupported`](super::ExportError::Unsupported) rather than
//! returning a placeholder: `Ok("… not yet implemented")` once gave callers a
//! zero exit status and a file full of prose, which a script cannot tell from
//! a real diagram.

/// Why every Mermaid export is refused, for the error message.
pub(super) const NOT_YET: &str = "not yet written";
