pub use semver::{Error, Version};
use std::cmp::Ordering;

pub fn parse_version(value: &str) -> Result<Version, Error> {
    Version::parse(value)
}

/// SemVer precedence ignores build metadata.
pub fn compare_versions(left: &Version, right: &Version) -> Ordering {
    left.cmp_precedence(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_precedence_instead_of_text() {
        let ordered = ["3.0.9", "3.0.10-rc.2", "3.0.10-rc.10", "3.0.10"];
        for pair in ordered.windows(2) {
            let left = parse_version(pair[0]).unwrap();
            let right = parse_version(pair[1]).unwrap();
            assert_eq!(compare_versions(&left, &right), Ordering::Less);
        }
        let first = parse_version("3.0.10+build.2").unwrap();
        let second = parse_version("3.0.10+build.3").unwrap();
        assert_eq!(compare_versions(&first, &second), Ordering::Equal);
    }

    #[test]
    fn rejects_malformed_versions() {
        for value in ["3.0", "v3.0.2", "03.0.2", "3.0.2-rc.01", "../3.0.2"] {
            assert!(parse_version(value).is_err(), "{value}");
        }
    }
}
