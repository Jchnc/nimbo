use futures::Stream;
use futures::stream::try_unfold;
use nimbo_core::{DriveId, FOLDER_MIME, FileId};
use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::model::{DriveFile, FILE_FIELDS, FilePage};
use crate::request::ApiRequest;
use crate::{DriveClient, DriveError, Query, SearchSpec};

/// Which corpus a listing searches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ListScope {
    /// The user's own files and those shared with them (`corpora=user`).
    #[default]
    User,
    /// Everything the user can reach, including shared drives (`corpora=allDrives`).
    AllDrives,
    /// A single shared drive (`corpora=drive`).
    Drive(DriveId),
}

/// Parameters of a `files.list` call; the page size comes from the client.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListParams {
    pub query: Option<Query>,
    /// `orderBy` expression, e.g. `viewedByMeTime desc`.
    pub order_by: Option<String>,
    /// `spaces` parameter, e.g. `drive`.
    pub spaces: Option<String>,
    pub scope: ListScope,
}

impl ListParams {
    /// Non-trashed children of a folder.
    pub fn children(parent: &FileId) -> Self {
        Self::with_query(Query::children_of(parent))
    }

    /// Children of a shared drive's root folder.
    pub fn shared_drive_root(drive: &DriveId) -> Self {
        Self {
            scope: ListScope::Drive(drive.clone()),
            ..Self::with_query(Query::children_of(&FileId::new(drive.as_str())))
        }
    }

    /// Non-trashed items whose name contains `text`.
    pub fn search(text: &str) -> Self {
        Self::with_query(Query::name_contains(text))
    }

    /// Non-trashed items matching every part of `spec`.
    pub fn advanced_search(spec: &SearchSpec) -> Self {
        Self::with_query(Query::search(spec))
    }

    /// Items in the trash.
    pub fn trashed() -> Self {
        Self::with_query(Query::trashed())
    }

    /// Starred items.
    pub fn starred() -> Self {
        Self::with_query(Query::starred())
    }

    /// Items shared with the user by others.
    pub fn shared_with_me() -> Self {
        Self::with_query(Query::shared_with_me())
    }

    /// Recently viewed items, newest first.
    pub fn recent() -> Self {
        Self {
            order_by: Some("viewedByMeTime desc".to_owned()),
            ..Self::with_query(Query::not_trashed())
        }
    }

    fn with_query(query: Query) -> Self {
        Self {
            query: Some(query),
            ..Self::default()
        }
    }
}

/// Changes to apply with `files.update`; unset fields stay untouched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileUpdate {
    pub name: Option<String>,
    pub starred: Option<bool>,
    pub trashed: Option<bool>,
    pub add_parents: Vec<FileId>,
    pub remove_parents: Vec<FileId>,
}

impl FileUpdate {
    fn body(&self) -> Value {
        let mut body = Map::new();
        if let Some(name) = &self.name {
            body.insert("name".into(), json!(name));
        }
        if let Some(starred) = self.starred {
            body.insert("starred".into(), json!(starred));
        }
        if let Some(trashed) = self.trashed {
            body.insert("trashed".into(), json!(trashed));
        }
        Value::Object(body)
    }
}

fn join_ids(ids: &[FileId]) -> String {
    ids.iter().map(FileId::as_str).collect::<Vec<_>>().join(",")
}

impl DriveClient {
    /// `files.list`: fetches one page.
    pub async fn files_list_page(
        &self,
        params: &ListParams,
        page_token: Option<&str>,
    ) -> Result<FilePage, DriveError> {
        let url = self.endpoints().api_url(&["files"])?;
        let mut request = ApiRequest::new(Method::GET, url)
            .param("fields", format!("nextPageToken,files({FILE_FIELDS})"))
            .param("pageSize", self.page_size().to_string())
            .param("supportsAllDrives", "true")
            .param_opt("q", params.query.as_ref().map(Query::as_str))
            .param_opt("orderBy", params.order_by.as_deref())
            .param_opt("spaces", params.spaces.as_deref())
            .param_opt("pageToken", page_token);
        request = match &params.scope {
            ListScope::User => request.param("corpora", "user"),
            ListScope::AllDrives => request
                .param("corpora", "allDrives")
                .param("includeItemsFromAllDrives", "true"),
            ListScope::Drive(drive) => request
                .param("corpora", "drive")
                .param("driveId", drive.as_str())
                .param("includeItemsFromAllDrives", "true"),
        };
        self.execute(request).await
    }

    /// `files.list`: streams every page, stopping after the first error.
    pub fn files_list(
        &self,
        params: ListParams,
    ) -> impl Stream<Item = Result<FilePage, DriveError>> + Send + '_ {
        // State: `Some(token)` while pages remain; the first token is `None`.
        try_unfold(Some(None::<String>), move |state| {
            let params = params.clone();
            async move {
                let Some(token) = state else {
                    return Ok(None);
                };
                let page = self.files_list_page(&params, token.as_deref()).await?;
                let next = page.next_page_token.clone().map(Some);
                Ok(Some((page, next)))
            }
        })
    }

    /// `files.get`: metadata of one file.
    pub async fn file_get(&self, id: &FileId) -> Result<DriveFile, DriveError> {
        let url = self.endpoints().api_url(&["files", id.as_str()])?;
        self.execute(
            ApiRequest::new(Method::GET, url)
                .param("fields", FILE_FIELDS)
                .param("supportsAllDrives", "true"),
        )
        .await
    }

    /// `files.create`: a new folder under `parent`.
    pub async fn folder_create(
        &self,
        name: &str,
        parent: &FileId,
    ) -> Result<DriveFile, DriveError> {
        let url = self.endpoints().api_url(&["files"])?;
        self.execute(
            ApiRequest::new(Method::POST, url)
                .param("fields", FILE_FIELDS)
                .param("supportsAllDrives", "true")
                .json(json!({
                    "name": name,
                    "mimeType": FOLDER_MIME,
                    "parents": [parent.as_str()],
                })),
        )
        .await
    }

    /// `files.update`: renames, stars, trashes or moves a file.
    pub async fn file_update(
        &self,
        id: &FileId,
        update: &FileUpdate,
    ) -> Result<DriveFile, DriveError> {
        let url = self.endpoints().api_url(&["files", id.as_str()])?;
        let mut request = ApiRequest::new(Method::PATCH, url)
            .param("fields", FILE_FIELDS)
            .param("supportsAllDrives", "true")
            .json(update.body());
        if !update.add_parents.is_empty() {
            request = request.param("addParents", join_ids(&update.add_parents));
        }
        if !update.remove_parents.is_empty() {
            request = request.param("removeParents", join_ids(&update.remove_parents));
        }
        self.execute(request).await
    }

    /// `files.delete`: permanently deletes a file, bypassing the trash.
    pub async fn file_delete(&self, id: &FileId) -> Result<(), DriveError> {
        let url = self.endpoints().api_url(&["files", id.as_str()])?;
        self.execute_empty(ApiRequest::new(Method::DELETE, url).param("supportsAllDrives", "true"))
            .await
    }

    /// `files.emptyTrash`: permanently deletes everything in the trash.
    pub async fn empty_trash(&self) -> Result<(), DriveError> {
        let url = self.endpoints().api_url(&["files", "trash"])?;
        self.execute_empty(ApiRequest::new(Method::DELETE, url))
            .await
    }
}
