use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use crate::UpdateError;

/// A semantic version as Nimbo tags its releases: `v1.2.3` or `1.2.3`, with
/// an optional pre-release suffix (`1.2.3-beta.1`) that sorts before the
/// release itself. Build metadata is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl FromStr for Version {
    type Err = UpdateError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || UpdateError::InvalidVersion(text.to_owned());
        let core = text.trim().trim_start_matches('v');
        let core = core.split_once('+').map_or(core, |(core, _)| core);
        let (core, pre) = match core.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_owned())),
            Some(_) => return Err(invalid()),
            None => (core, None),
        };
        let mut parts = core.split('.').map(|part| part.parse::<u64>());
        let (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch)), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(invalid());
        };
        Ok(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.pre {
            write!(f, "-{pre}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        text.parse().unwrap()
    }

    #[test]
    fn parses_tags_with_and_without_prefix() {
        assert_eq!(v("v0.3.1"), v("0.3.1"));
        assert_eq!(v("1.2.3+build.7").to_string(), "1.2.3");
        assert_eq!(v("1.0.0-rc.1").pre.as_deref(), Some("rc.1"));
    }

    #[test]
    fn rejects_malformed_versions() {
        for text in ["", "1.2", "1.2.3.4", "1.x.3", "1.2.3-"] {
            assert!(text.parse::<Version>().is_err(), "{text}");
        }
    }

    #[test]
    fn orders_numerically_with_pre_releases_first() {
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("1.0.0-rc.2"));
        assert!(v("1.0.0-rc.2") > v("1.0.0-rc.1"));
    }
}
