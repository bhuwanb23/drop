//! Name validation helpers for the greeting service fixture.

use crate::MAX_NAME_LENGTH;

/// Returns true when `name` is non-empty and within the maximum
/// supported length.
pub fn validate_name(name: &str) -> bool {
    name.len() <= MAX_NAME_LENGTH && !name.is_empty()
}

#[cfg(test)]
mod tests {
    use super::validate_name;

    #[test]
    fn test_validate_name_valid() {
        assert!(validate_name("Ada"));
    }

    #[test]
    fn test_validate_name_empty() {
        assert!(!validate_name(""));
    }
}
