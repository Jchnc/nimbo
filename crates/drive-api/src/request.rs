//! Description of one API call, replayable across retry attempts.

use reqwest::{Client, Method, RequestBuilder};
use serde_json::Value;
use url::Url;

/// A request that can be built again for every attempt.
#[derive(Debug, Clone)]
pub(crate) struct ApiRequest {
    pub method: Method,
    pub url: Url,
    pub query: Vec<(&'static str, String)>,
    pub body: Option<Value>,
}

impl ApiRequest {
    pub fn new(method: Method, url: Url) -> Self {
        Self {
            method,
            url,
            query: Vec::new(),
            body: None,
        }
    }

    pub fn param(mut self, key: &'static str, value: impl Into<String>) -> Self {
        self.query.push((key, value.into()));
        self
    }

    pub fn param_opt(self, key: &'static str, value: Option<&str>) -> Self {
        match value {
            Some(value) => self.param(key, value),
            None => self,
        }
    }

    pub fn json(mut self, body: Value) -> Self {
        self.body = Some(body);
        self
    }

    /// Builds the HTTP request for one attempt (without authorization).
    pub fn build(&self, http: &Client) -> RequestBuilder {
        let builder = http
            .request(self.method.clone(), self.url.clone())
            .query(&self.query);
        match &self.body {
            Some(body) => builder.json(body),
            None => builder,
        }
    }
}
