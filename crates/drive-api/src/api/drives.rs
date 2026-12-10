use reqwest::Method;

use crate::model::{DriveList, SharedDrive};
use crate::request::ApiRequest;
use crate::{DriveClient, DriveError};

/// `drives.list` accepts at most 100 results per page.
const MAX_DRIVES_PAGE_SIZE: u32 = 100;

impl DriveClient {
    /// `drives.list`: every shared drive the user can access.
    pub async fn drives_list(&self) -> Result<Vec<SharedDrive>, DriveError> {
        let url = self.endpoints().api_url(&["drives"])?;
        let page_size = self.page_size().min(MAX_DRIVES_PAGE_SIZE);
        let mut drives = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let page: DriveList = self
                .execute(
                    ApiRequest::new(Method::GET, url.clone())
                        .param("fields", "nextPageToken,drives(id,name)")
                        .param("pageSize", page_size.to_string())
                        .param_opt("pageToken", token.as_deref()),
                )
                .await?;
            drives.extend(page.drives);
            match page.next_page_token {
                Some(next) => token = Some(next),
                None => return Ok(drives),
            }
        }
    }
}
