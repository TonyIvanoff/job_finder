//! The text fields of a job posting that the pure scoring functions read.

/// Borrowed view of a job's text, as scraped (spec §5): scoring functions
/// take this instead of a storage type, so jf-core stays free of jf-store.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JobText<'a> {
    /// Job title.
    pub title: &'a str,
    /// Employer name; may be empty.
    pub company: &'a str,
    /// Short listing details (company, place, salary line, …).
    pub details: &'a str,
    /// Full description from the detail page; may be empty.
    pub description: &'a str,
    /// Job URL.
    pub url: &'a str,
}
