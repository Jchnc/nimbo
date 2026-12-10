use nimbo_core::DriveId;
use reqwest::Method;
use serde::Deserialize;

use crate::model::{Change, ChangesPage, FILE_FIELDS};
use crate::request::ApiRequest;
use crate::{DriveClient, DriveError};

/// All changes since a page token, with the token to resume from next time.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeSet {
    pub changes: Vec<Change>,
    pub new_start_page_token: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartPageToken {
    start_page_token: String,
}

impl DriveClient {
    /// `changes.getStartPageToken`: the token marking "now".
    ///
    /// With `drive`, the token is scoped to that shared drive.
    pub async fn changes_start_page_token(
        &self,
        drive: Option<&DriveId>,
    ) -> Result<String, DriveError> {
        let url = self.endpoints().api_url(&["changes", "startPageToken"])?;
        let response: StartPageToken = self
            .execute(
                ApiRequest::new(Method::GET, url)
                    .param("supportsAllDrives", "true")
                    .param_opt("driveId", drive.map(DriveId::as_str)),
            )
            .await?;
        Ok(response.start_page_token)
    }

    /// `changes.list`: fetches one page of changes after `page_token`.
    pub async fn changes_list_page(&self, page_token: &str) -> Result<ChangesPage, DriveError> {
        let url = self.endpoints().api_url(&["changes"])?;
        let fields = format!(
            "nextPageToken,newStartPageToken,\
             changes(changeType,removed,fileId,driveId,time,file({FILE_FIELDS}))"
        );
        self.execute(
            ApiRequest::new(Method::GET, url)
                .param("pageToken", page_token)
                .param("pageSize", self.page_size().to_string())
                .param("fields", fields)
                .param("includeRemoved", "true")
                .param("includeItemsFromAllDrives", "true")
                .param("supportsAllDrives", "true"),
        )
        .await
    }

    /// `changes.list`: follows every page after `page_token` and returns
    /// all changes with the token to store for the next poll.
    pub async fn changes_list(&self, page_token: &str) -> Result<ChangeSet, DriveError> {
        let mut changes = Vec::new();
        let mut token = page_token.to_owned();
        loop {
            let page = self.changes_list_page(&token).await?;
            changes.extend(page.changes);
            match (page.next_page_token, page.new_start_page_token) {
                (Some(next), _) => token = next,
                (None, Some(new_start_page_token)) => {
                    return Ok(ChangeSet {
                        changes,
                        new_start_page_token,
                    });
                }
                (None, None) => return Err(DriveError::MissingField("newStartPageToken")),
            }
        }
    }
}
