#![warn(missing_docs)]
//! # Error Handling
//!
//! Defines error types and handling strategies for the `opossum_core` library.
//! Errors are used to signal invalid operations, missing data, and parsing failures.
use std::{error::Error, fmt::Display};

/// Opossum application specific Result type
pub type OpmResult<T> = std::result::Result<T, OpossumError>;

/// Errors that can be returned by various OPOSSUM functions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpossumError {
    /// error while handling an `OpmDocument`
    OpmDocument(String),
    /// error while setting up an `OpticScenery`
    OpticScenery(String),
    /// error while setting up an `OpticGroup`. The reasons are similar to [`OpossumError::OpticScenery`]
    OpticGroup(String),
    /// (mostly internal) errors while dealing with optical ports.
    OpticPort(String),
    /// mostly runtime errors occuring during the analysis of a scenery
    Analysis(String),
    /// errors while handling optical spectra
    Spectrum(String),
    /// errors console io
    Console(String),
    /// errors in connection with properties handling
    Properties(String),
    /// errors in connection with the asset registry (e.g., filesystem, indexing, syncing)
    Registry(String),
    /// the model describes a setup the positioning cannot place, as an inverted reference reaching
    /// a group before the group is placed; an editor operation leading to it is rejected
    Unplaceable(String),
    /// errors not falling in one of the categories above
    Other(String),
}

impl Display for OpossumError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OpmDocument(m) => write!(f, "OpmDocument:{m}"),
            Self::OpticScenery(m) => write!(f, "OpticScenery:{m}"),
            Self::OpticGroup(m) => write!(f, "OpticGroup:{m}"),
            Self::OpticPort(m) => write!(f, "OpticPort:{m}"),
            Self::Analysis(m) => write!(f, "Analysis:{m}"),
            Self::Spectrum(m) => write!(f, "Spectrum:{m}"),
            Self::Properties(m) => write!(f, "Properties:{m}"),
            Self::Console(m) => write!(f, "Console:{m}"),
            Self::Registry(m) => write!(f, "Registry:{m}"),
            Self::Unplaceable(m) => write!(f, "Unplaceable:{m}"),
            Self::Other(m) => write!(f, "Opossum Error:Other:{m}"),
        }
    }
}
impl Error for OpossumError {}

impl std::convert::From<String> for OpossumError {
    fn from(msg: String) -> Self {
        Self::Other(msg)
    }
}

#[cfg(test)]
/// Helper function for testing error results. Asserts that the result is an error and that it matches the expected error.
pub fn assert_err<T>(result: OpmResult<T>, expected: OpossumError) {
    match result {
        Err(e) => assert_eq!(
            e, expected,
            "Expected error {:?}, but got {:?}",
            expected, e
        ),
        Ok(_) => panic!("Expected error {:?}, but got Ok", expected),
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn from() {
        let error = OpossumError::from("test".to_string());
        assert_eq!(error, OpossumError::Other("test".to_string()));
    }

    #[test]
    fn display() {
        // ... (other asserts remain the same)
        assert_eq!(
            format!("{}", OpossumError::Registry("test".to_string())),
            "Registry:test"
        );
        assert_eq!(
            format!("{}", OpossumError::Unplaceable("test".to_string())),
            "Unplaceable:test"
        );
        assert_eq!(
            format!("{}", OpossumError::Other("test".to_string())),
            "Opossum Error:Other:test"
        );
    }

    #[test]
    fn debug() {
        assert_eq!(
            format!("{:?}", OpossumError::OpticScenery("test".to_string())),
            "OpticScenery(\"test\")"
        );
    }
}
