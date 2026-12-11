//! Parser errors. The `Display` text equals the error string of the TS `Result`.

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    /// The item is not in the database (`"item.unknown"`).
    #[error("item.unknown")]
    Unknown,
    /// Anything the TS code reports as `"item.parse_error"`, including its
    /// internal exceptions (`TypeError`s on `undefined`, `throw new Error`).
    #[error("item.parse_error")]
    ParseError,
    /// The item is in another language than the configured one.
    #[error("item.wrong_language|{found}|{expected}")]
    WrongLanguage { found: String, expected: String },
}
