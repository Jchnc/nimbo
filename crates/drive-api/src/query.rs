//! Builder for the `q` parameter of `files.list`.

use std::fmt;

use nimbo_core::FileId;

/// A Drive search query (`q`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query(String);

impl Query {
    /// Wraps an already formed query string.
    pub fn raw(query: impl Into<String>) -> Self {
        Self(query.into())
    }

    /// Non-trashed children of a folder.
    pub fn children_of(parent: &FileId) -> Self {
        Self(format!(
            "'{}' in parents and trashed=false",
            escape_literal(parent.as_str())
        ))
    }

    /// Non-trashed items whose name contains `text`.
    pub fn name_contains(text: &str) -> Self {
        Self(format!(
            "name contains '{}' and trashed=false",
            escape_literal(text)
        ))
    }

    /// Items in the trash.
    pub fn trashed() -> Self {
        Self::raw("trashed=true")
    }

    /// Non-trashed starred items.
    pub fn starred() -> Self {
        Self::raw("starred=true and trashed=false")
    }

    /// Non-trashed items shared with the user by others.
    pub fn shared_with_me() -> Self {
        Self::raw("sharedWithMe=true and trashed=false")
    }

    /// Every non-trashed item.
    pub fn not_trashed() -> Self {
        Self::raw("trashed=false")
    }

    /// Conjunction of two queries.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self(format!("({}) and ({})", self.0, other.0))
    }

    /// The query as sent to the API.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Escapes `\` and `'` so `text` can sit inside a single-quoted query literal.
pub fn escape_literal(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\\' | '\'') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_backslash_and_quote() {
        assert_eq!(escape_literal(r"it's a\b"), r"it\'s a\\b");
        assert_eq!(escape_literal("plain"), "plain");
    }

    #[test]
    fn builds_common_queries() {
        assert_eq!(
            Query::children_of(&FileId::new("abc")).as_str(),
            "'abc' in parents and trashed=false"
        );
        assert_eq!(
            Query::name_contains("O'Neil").as_str(),
            r"name contains 'O\'Neil' and trashed=false"
        );
    }

    #[test]
    fn and_parenthesizes_operands() {
        let query = Query::starred().and(Query::name_contains("x"));
        assert_eq!(
            query.as_str(),
            "(starred=true and trashed=false) and (name contains 'x' and trashed=false)"
        );
    }
}
