//! Resumable upload (PLAN §3.5): session, chunked `PUT`s, offset queries.

use std::convert::Infallible;
use std::time::Duration;

use bytes::Bytes;
use futures::StreamExt;
use nimbo_drive_api::DriveError;
use nimbo_drive_api::model::{DriveFile, FILE_FIELDS};
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, LOCATION, RANGE, RETRY_AFTER};
use reqwest::{Body, Response};
use tracing::{debug, warn};
use url::Url;

use super::reader::{Chunk, ChunkReader};
use super::{complete, metadata};
use crate::error::TransferError;
use crate::job::{Job, Outcome};
use crate::net::upload_url;

/// Size of the pieces a chunk body is handed to the socket in; progress is
/// reported per piece so the speed readout moves within a chunk.
const BODY_PIECE: usize = 256 * 1024;

/// What the session answered to a chunk or to an offset query.
enum Reply {
    /// Bytes `0..n` are stored; send from `n`.
    Continue(u64),
    /// The upload finished; here is the created file.
    Complete(Box<DriveFile>),
    /// The session no longer exists.
    Expired,
    /// A transient failure; try again after backing off.
    Retry {
        after: Option<Duration>,
        reason: String,
    },
}

enum Flow {
    Finished(Outcome),
    /// The session expired; start over with a new one.
    Restart,
}

pub(super) async fn run(job: &Job, total: u64) -> Result<Outcome, TransferError> {
    let record = job.record()?;
    let mut reader = ChunkReader::new(record.local_path, job.config.chunk_size.bytes(), total);
    for _ in 0..job.client.retry_policy().max_attempts {
        match transfer(job, &mut reader, total).await? {
            Flow::Finished(outcome) => return Ok(outcome),
            Flow::Restart => {
                debug!(id = %job.id, "upload session expired, starting over");
                job.update(|record| {
                    record.session_uri = None;
                    record.done_bytes = 0;
                });
                job.persist().await;
            }
        }
    }
    Err(TransferError::Protocol(
        "the upload session expired repeatedly".to_owned(),
    ))
}

/// Drives one session from its current offset to completion.
async fn transfer(job: &Job, reader: &mut ChunkReader, total: u64) -> Result<Flow, TransferError> {
    let mut failures = 0;
    let saved = job
        .record()?
        .session_uri
        .and_then(|uri| Url::parse(&uri).ok());
    let (session, start) = match saved {
        Some(session) => match settle(job, &session, total, &mut failures).await? {
            Reply::Continue(start) => (session, start),
            Reply::Complete(file) => return finish(job, reader, &file).await,
            _ => return Ok(Flow::Restart),
        },
        None => (open_session(job, total).await?, 0),
    };
    let mut offset = confirm(job, start, total).await?;
    loop {
        if job.pause_requested() {
            return Ok(Flow::Finished(Outcome::Paused));
        }
        let chunk = reader.chunk(offset).await?;
        let end = chunk.offset + chunk.data.len() as u64;
        if end < total {
            reader.prefetch(end);
        }

        let reply = send_chunk(job, &session, &chunk, total).await?;
        let (after, reason) = match reply {
            Reply::Continue(next) if next > chunk.offset => {
                failures = 0;
                offset = confirm(job, next, total).await?;
                continue;
            }
            Reply::Continue(_) => (None, "the server stored none of the chunk".to_owned()),
            Reply::Complete(file) => return finish(job, reader, &file).await,
            Reply::Expired => return Ok(Flow::Restart),
            Reply::Retry { after, reason } => (after, reason),
        };

        failures += 1;
        give_up_if_exhausted(job, failures, &reason)?;
        job.client.backoff(failures, after).await;
        match settle(job, &session, total, &mut failures).await? {
            Reply::Continue(next) => offset = confirm(job, next, total).await?,
            Reply::Complete(file) => return finish(job, reader, &file).await,
            _ => return Ok(Flow::Restart),
        }
    }
}

/// Persists the confirmed offset after a chunk.
async fn confirm(job: &Job, offset: u64, total: u64) -> Result<u64, TransferError> {
    if offset > total {
        return Err(TransferError::Protocol(format!(
            "the server reports {offset} bytes of a {total}-byte upload"
        )));
    }
    job.progress(offset);
    job.persist().await;
    Ok(offset)
}

async fn finish(
    job: &Job,
    reader: &mut ChunkReader,
    file: &DriveFile,
) -> Result<Flow, TransferError> {
    let local_md5 = reader.digest().await?;
    complete(job, file, &local_md5).map(Flow::Finished)
}

fn give_up_if_exhausted(job: &Job, failures: u32, reason: &str) -> Result<(), TransferError> {
    if failures >= job.client.retry_policy().max_attempts {
        return Err(TransferError::RetriesExhausted {
            attempts: failures,
            reason: reason.to_owned(),
        });
    }
    Ok(())
}

/// Queries the stored offset, backing off through transient failures.
async fn settle(
    job: &Job,
    session: &Url,
    total: u64,
    failures: &mut u32,
) -> Result<Reply, TransferError> {
    loop {
        let reply = classify(
            job.client
                .send_once(|http| {
                    http.put(session.clone())
                        .header(CONTENT_RANGE, format!("bytes */{total}"))
                })
                .await,
        )
        .await?;
        let Reply::Retry { after, reason } = reply else {
            return Ok(reply);
        };
        *failures += 1;
        give_up_if_exhausted(job, *failures, &reason)?;
        job.client.backoff(*failures, after).await;
    }
}

/// Creates the session, saving its URI before any data moves.
async fn open_session(job: &Job, total: u64) -> Result<Url, TransferError> {
    let url = upload_url(
        &job.client,
        &["files"],
        &[
            ("uploadType", "resumable"),
            ("supportsAllDrives", "true"),
            ("fields", FILE_FIELDS),
        ],
    )?;
    let body = metadata(job)?;
    let response = job
        .client
        .send_authorized(|http| {
            http.post(url.clone())
                .header(CONTENT_TYPE, "application/json; charset=UTF-8")
                .header("X-Upload-Content-Length", total)
                .body(body.clone())
        })
        .await?;
    let session = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| Url::parse(value).ok())
        .ok_or_else(|| {
            TransferError::Protocol("the session response has no valid Location header".to_owned())
        })?;
    job.update(|record| {
        record.session_uri = Some(session.to_string());
        record.done_bytes = 0;
    });
    job.persist().await;
    Ok(session)
}

async fn send_chunk(
    job: &Job,
    session: &Url,
    chunk: &Chunk,
    total: u64,
) -> Result<Reply, TransferError> {
    let length = chunk.data.len() as u64;
    let range = format!(
        "bytes {}-{}/{total}",
        chunk.offset,
        chunk.offset + length - 1
    );
    let body = progress_body(job.clone(), chunk.offset, chunk.data.clone());
    classify(
        job.client
            .send_once(|http| {
                http.put(session.clone())
                    .header(CONTENT_RANGE, range)
                    .header(CONTENT_LENGTH, length)
                    .body(body)
            })
            .await,
    )
    .await
}

/// A request body that reports progress as it is consumed.
fn progress_body(job: Job, base: u64, data: Bytes) -> Body {
    let mut sent = 0u64;
    let pieces = (0..data.len())
        .step_by(BODY_PIECE)
        .map(move |start| data.slice(start..data.len().min(start + BODY_PIECE)));
    Body::wrap_stream(futures::stream::iter(pieces).map(move |piece| {
        sent += piece.len() as u64;
        job.progress(base + sent);
        Ok::<_, Infallible>(piece)
    }))
}

/// Interprets a session response (PLAN §3.5, steps 3 and 4).
async fn classify(response: Result<Response, DriveError>) -> Result<Reply, TransferError> {
    let response = match response {
        Ok(response) => response,
        Err(DriveError::Network(_)) => {
            return Ok(Reply::Retry {
                after: None,
                reason: "network error".to_owned(),
            });
        }
        Err(error) => return Err(error.into()),
    };
    let status = response.status();
    match status.as_u16() {
        308 => range_end(&response).map(Reply::Continue),
        200 | 201 => match response.bytes().await {
            Ok(body) => serde_json::from_slice(&body)
                .map(|file| Reply::Complete(Box::new(file)))
                .map_err(|error| {
                    TransferError::Protocol(format!("undecodable upload response: {error}"))
                }),
            Err(_) => Ok(Reply::Retry {
                after: None,
                reason: "network error".to_owned(),
            }),
        },
        404 | 410 => Ok(Reply::Expired),
        429 | 500..=599 => {
            let after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse().ok())
                .map(Duration::from_secs);
            warn!(
                status = status.as_u16(),
                "upload session answered with a transient error"
            );
            Ok(Reply::Retry {
                after,
                reason: format!("HTTP {}", status.as_u16()),
            })
        }
        _ => Err(DriveError::Http {
            status: status.as_u16(),
            reason: None,
            message: status
                .canonical_reason()
                .unwrap_or("request rejected")
                .to_owned(),
        }
        .into()),
    }
}

/// Offset to continue from, given a `308` response: the `Range` header
/// (`bytes=0-N`) names the last stored byte; without it nothing is stored.
fn range_end(response: &Response) -> Result<u64, TransferError> {
    let Some(value) = response.headers().get(RANGE) else {
        return Ok(0);
    };
    value
        .to_str()
        .ok()
        .and_then(|text| text.trim().strip_prefix("bytes="))
        .and_then(|span| span.split_once('-'))
        .and_then(|(_, last)| last.trim().parse::<u64>().ok())
        .map(|last| last + 1)
        .ok_or_else(|| {
            TransferError::Protocol("malformed Range header in a 308 response".to_owned())
        })
}
