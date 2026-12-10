//! The `Permission` resource.

use serde::Deserialize;
use serde_json::{Value, json};

/// Access level that can be granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Reader,
    Commenter,
    Writer,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::Reader => "reader",
            Self::Commenter => "commenter",
            Self::Writer => "writer",
        }
    }
}

/// Who a new permission is granted to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionTarget {
    /// Anyone with the link.
    Anyone,
    /// A specific user, by email address.
    User(String),
}

/// Parameters of `permissions.create`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPermission {
    pub target: PermissionTarget,
    pub role: Role,
}

impl NewPermission {
    /// "Anyone with the link" with the given role.
    pub fn anyone(role: Role) -> Self {
        Self {
            target: PermissionTarget::Anyone,
            role,
        }
    }

    /// A specific user with the given role.
    pub fn user(email: impl Into<String>, role: Role) -> Self {
        Self {
            target: PermissionTarget::User(email.into()),
            role,
        }
    }

    pub(crate) fn to_json(&self) -> Value {
        match &self.target {
            PermissionTarget::Anyone => json!({
                "type": "anyone",
                "role": self.role.as_str(),
                "allowFileDiscovery": false,
            }),
            PermissionTarget::User(email) => json!({
                "type": "user",
                "role": self.role.as_str(),
                "emailAddress": email,
            }),
        }
    }
}

/// A created permission.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub role: String,
    pub email_address: Option<String>,
}
