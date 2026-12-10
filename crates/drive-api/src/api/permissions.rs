use nimbo_core::FileId;
use reqwest::Method;

use crate::model::{NewPermission, Permission, PermissionPage};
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

    /// `permissions.list`: everyone with access to a file, across all pages.
    pub async fn permissions_list(&self, file: &FileId) -> Result<Vec<Permission>, DriveError> {
        let url = self
            .endpoints()
            .api_url(&["files", file.as_str(), "permissions"])?;
        let mut all = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let page: PermissionPage = self
                .execute(
                    ApiRequest::new(Method::GET, url.clone())
                        .param(
                            "fields",
                            "nextPageToken,permissions(id,type,role,emailAddress,displayName)",
                        )
                        .param("pageSize", "100")
                        .param("supportsAllDrives", "true")
                        .param_opt("pageToken", token.as_deref()),
                )
                .await?;
            all.extend(page.permissions);
            match page.next_page_token {
                Some(next) => token = Some(next),
                None => return Ok(all),
            }
        }
    }

    /// `permissions.delete`: removes one permission, such as link sharing.
    pub async fn permission_delete(
        &self,
        file: &FileId,
        permission_id: &str,
    ) -> Result<(), DriveError> {
        let url =
            self.endpoints()
                .api_url(&["files", file.as_str(), "permissions", permission_id])?;
        self.execute_empty(ApiRequest::new(Method::DELETE, url).param("supportsAllDrives", "true"))
            .await
    }
}
