use reqwest::Method;

use crate::model::About;
use crate::request::ApiRequest;
use crate::{DriveClient, DriveError};

const ABOUT_FIELDS: &str = "user(displayName,emailAddress,photoLink),\
storageQuota(limit,usage,usageInDrive,usageInDriveTrash)";

impl DriveClient {
    /// `about.get`: the signed-in user and storage quota.
    pub async fn about(&self) -> Result<About, DriveError> {
        let url = self.endpoints().api_url(&["about"])?;
        self.execute(ApiRequest::new(Method::GET, url).param("fields", ABOUT_FIELDS))
            .await
    }
}
