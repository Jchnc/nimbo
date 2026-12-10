use nimbo_core::FileId;
use reqwest::Method;

use crate::model::{NewPermission, Permission};
use crate::request::ApiRequest;
use crate::{DriveClient, DriveError};

impl DriveClient {
    /// `permissions.create`: shares a file with a user or with anyone who has the link.
    pub async fn permission_create(
        &self,
        file: &FileId,
        permission: &NewPermission,
    ) -> Result<Permission, DriveError> {
        let url = self
            .endpoints()
            .api_url(&["files", file.as_str(), "permissions"])?;
        self.execute(
            ApiRequest::new(Method::POST, url)
                .param("fields", "id,type,role,emailAddress")
                .param("supportsAllDrives", "true")
                .json(permission.to_json()),
        )
        .await
    }
}
