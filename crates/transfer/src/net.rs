//! Small helpers shared by uploads and downloads.

use nimbo_drive_api::DriveClient;
use url::Url;

use crate::error::TransferError;
use nimbo_drive_api::DriveError;

/// `{api}/{segments...}?{query}` with every segment percent-encoded.
pub(crate) fn api_url(
    client: &DriveClient,
    segments: &[&str],
    query: &[(&str, &str)],
) -> Result<Url, TransferError> {
    build(&client.endpoints().api, segments, query)
}

/// `{upload}/{segments...}?{query}`.
pub(crate) fn upload_url(
    client: &DriveClient,
    segments: &[&str],
    query: &[(&str, &str)],
) -> Result<Url, TransferError> {
    build(&client.endpoints().upload, segments, query)
}

fn build(base: &str, segments: &[&str], query: &[(&str, &str)]) -> Result<Url, TransferError> {
    let mut url = Url::parse(base).map_err(DriveError::from)?;
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty().extend(segments);
    }
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url)
}

/// Strips the URL from a transport error before it is stored or displayed:
/// session URLs embed credentials.
pub(crate) fn network_error(error: reqwest::Error) -> TransferError {
    DriveError::Network(error.without_url()).into()
}
