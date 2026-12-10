use std::fmt;

use nimbo_config::OAuth;

use crate::error::{AuthError, Result};

const CLIENT_ID_VAR: &str = "GOOGLE_CLIENT_ID";
const CLIENT_SECRET_VAR: &str = "GOOGLE_CLIENT_SECRET";

/// OAuth client credentials of the Google Cloud project.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientCredentials {
    pub client_id: String,
    pub client_secret: String,
}

impl fmt::Debug for ClientCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientCredentials")
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .finish()
    }
}

impl ClientCredentials {
    /// Resolves credentials by priority: user config, then the `GOOGLE_CLIENT_ID` /
    /// `GOOGLE_CLIENT_SECRET` environment variables, then values embedded at build time.
    ///
    /// Each source counts only when it provides both values.
    ///
    /// # Errors
    /// [`AuthError::MissingCredentials`] when no source is complete.
    pub fn resolve(user: &OAuth) -> Result<Self> {
        resolve_with(
            user,
            |name| std::env::var(name).ok(),
            (
                option_env!("GOOGLE_CLIENT_ID"),
                option_env!("GOOGLE_CLIENT_SECRET"),
            ),
        )
    }
}

fn resolve_with(
    user: &OAuth,
    env: impl Fn(&str) -> Option<String>,
    built_in: (Option<&str>, Option<&str>),
) -> Result<ClientCredentials> {
    pair(user.client_id.as_deref(), user.client_secret.as_deref())
        .or_else(|| {
            let (id, secret) = (env(CLIENT_ID_VAR), env(CLIENT_SECRET_VAR));
            pair(id.as_deref(), secret.as_deref())
        })
        .or_else(|| pair(built_in.0, built_in.1))
        .ok_or(AuthError::MissingCredentials)
}

/// Builds credentials when both values are present and non-blank.
fn pair(id: Option<&str>, secret: Option<&str>) -> Option<ClientCredentials> {
    Some(ClientCredentials {
        client_id: non_blank(id)?.to_owned(),
        client_secret: non_blank(secret)?.to_owned(),
    })
}

fn non_blank(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oauth(id: &str, secret: &str) -> OAuth {
        OAuth {
            client_id: Some(id.into()),
            client_secret: Some(secret.into()),
        }
    }

    fn env_of(id: &'static str, secret: &'static str) -> impl Fn(&str) -> Option<String> {
        move |name| match name {
            CLIENT_ID_VAR => Some(id.into()),
            CLIENT_SECRET_VAR => Some(secret.into()),
            _ => None,
        }
    }

    #[test]
    fn user_config_wins() {
        let got = resolve_with(
            &oauth("u", "us"),
            env_of("e", "es"),
            (Some("b"), Some("bs")),
        );
        assert_eq!(got.unwrap().client_id, "u");
    }

    #[test]
    fn env_beats_build_time() {
        let got = resolve_with(
            &OAuth::default(),
            env_of("e", "es"),
            (Some("b"), Some("bs")),
        );
        assert_eq!(got.unwrap().client_id, "e");
    }

    #[test]
    fn falls_back_to_build_time() {
        let got = resolve_with(&OAuth::default(), |_| None, (Some("b"), Some("bs")));
        let got = got.unwrap();
        assert_eq!(
            (got.client_id.as_str(), got.client_secret.as_str()),
            ("b", "bs")
        );
    }

    #[test]
    fn incomplete_or_blank_sources_are_skipped() {
        let half = OAuth {
            client_id: Some("u".into()),
            client_secret: None,
        };
        let got = resolve_with(&half, env_of("  ", "es"), (Some("b"), Some("bs")));
        assert_eq!(got.unwrap().client_id, "b");
    }

    #[test]
    fn reports_missing_credentials() {
        let got = resolve_with(&OAuth::default(), |_| None, (None, None));
        assert!(matches!(got, Err(AuthError::MissingCredentials)));
    }

    #[test]
    fn debug_hides_secret() {
        let shown = format!("{:?}", pair(Some("id"), Some("hunter2")).unwrap());
        assert!(!shown.contains("hunter2"));
    }
}
