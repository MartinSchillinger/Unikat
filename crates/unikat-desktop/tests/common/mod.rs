//! A release channel on this computer, for the tests of updates.
#![allow(dead_code)] // Not every test program needs everything.

use std::time::Duration;

use serde_json::json;
use unikat_desktop::update::UpdateSource;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const PACKAGE: &[u8] = include_bytes!("../fixtures/update-package.bin");
const SIGNATURE: &str = include_str!("../fixtures/update-package.bin.sig");
/// The public half of the key that signed [`PACKAGE`].
pub const TEST_KEY: &str = include_str!("../fixtures/update-test-key.pub");

/// A manifest server for one release, with the package for every platform.
pub async fn server(version: &str, package: &'static [u8]) -> MockServer {
    server_at(version, package, None).await
}

/// Like [`server`], with the package at another address.
pub async fn server_at(version: &str, package: &'static [u8], url: Option<String>) -> MockServer {
    let server = MockServer::start().await;
    let url = url.unwrap_or_else(|| format!("{}/download/unikat-package", server.uri()));
    let platforms: serde_json::Map<String, serde_json::Value> = [
        ("linux-x86_64", "appimage"),
        ("linux-aarch64", "appimage"),
        ("macos-x86_64", "app"),
        ("macos-aarch64", "app"),
        ("windows-x86_64", "nsis"),
        ("windows-aarch64", "nsis"),
    ]
    .into_iter()
    .map(|(platform, format)| {
        (platform.to_owned(), json!({ "url": url, "signature": SIGNATURE.trim(), "format": format }))
    })
    .collect();
    let manifest = json!({
        "version": version,
        "pub_date": "2026-12-17T08:00:00Z",
        "platforms": platforms,
    });
    Mock::given(method("GET"))
        .and(path("/latest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(manifest))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/download/unikat-package"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(package))
        .mount(&server)
        .await;
    server
}

pub fn source(server: &MockServer, current: &str, key: &str) -> UpdateSource {
    UpdateSource {
        manifest: format!("{}/latest.json", server.uri()).parse().unwrap(),
        public_key: key.trim().to_owned(),
        current_version: current.parse().unwrap(),
        check_limit: Duration::from_secs(1),
    }
}
