//! OneDrive as a server on this computer plays it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use wiremock::matchers::{any, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::*;
use crate::Error;
use crate::picture::PictureSize;
use crate::quick_xor::QuickXor;
use crate::secrets::MemorySecrets;
use crate::storage::{Checksum, ChecksumKind, Content, FileEntry, Found, NewFile, Reason, Storage, Unchecked};

#[test]
fn a_drive_has_one_key_however_it_is_written() {
    assert_eq!(drive_key("D4648F06C91D9D3"), "0d4648f06c91d9d3");
    assert_eq!(drive_key("0d4648f06c91d9d3"), "0d4648f06c91d9d3");
    // Upper and lower case matter for business accounts.
    assert_eq!(drive_key("b!Xy-Z_9"), "b!Xy-Z_9");
}

/// Saved accounts have to stay readable for later versions.
#[test]
fn accounts_keep_their_form_when_saved() {
    let account = Account {
        id: AccountId("0d4648f06c91d9d3".into()),
        kind: AccountKind::Personal,
        email: "ada@example.org".into(),
        shared_access: false,
    };
    let saved = serde_json::json!({
        "id": "0d4648f06c91d9d3", "kind": "personal", "email": "ada@example.org", "shared_access": false
    });
    assert_eq!(serde_json::to_value(&account).unwrap(), saved);
    assert_eq!(serde_json::from_value::<Account>(saved).unwrap(), account);
}

#[test]
fn only_shared_folders_need_the_right_to_all_files() {
    assert!(!Access::Own.scopes().contains(".All"));
    assert!(Access::Shared.scopes().contains("Files.ReadWrite.All"));
}

const DRIVE: &str = "0d4648f06c91d9d3";
/// The keychain entry of the account.
const ENTRY: &str = "onedrive/0d4648f06c91d9d3";

struct Cloud {
    server: MockServer,
    secrets: Arc<MemorySecrets>,
    onedrive: Arc<OneDrive>,
}

fn onedrive(server: &MockServer, secrets: Arc<dyn SecretStore>) -> Arc<OneDrive> {
    let url = |path: &str| Url::parse(&format!("{}{path}", server.uri())).unwrap();
    let mut onedrive = OneDrive::new(App::at("app-1", url("/login/"), url("/v1.0/")), secrets).unwrap();
    let short = Duration::from_millis(5);
    onedrive.patience = Patience { first: short, longest: short, longest_asked: Duration::from_secs(3), attempts: 3 };
    Arc::new(onedrive)
}

fn ok(body: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

fn failed(status: u16) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({"error": {"code": "someCode", "message": "Some reason"}}))
}

fn tokens(access: &str, refresh: &str, scope: &str) -> ResponseTemplate {
    ok(json!({"access_token": access, "refresh_token": refresh, "expires_in": 3600, "scope": scope}))
}

impl Cloud {
    /// A server without files, and an account that is signed in.
    async fn start() -> Self {
        let cloud = Self::signed_out().await;
        cloud.secrets.set(ENTRY, "refresh-1").unwrap();
        cloud.on("POST", "/login/common/oauth2/v2.0/token", tokens("access-1", "refresh-1", "")).await;
        cloud
    }

    async fn signed_out() -> Self {
        let server = MockServer::start().await;
        let secrets = Arc::new(MemorySecrets::default());
        let onedrive = onedrive(&server, secrets.clone());
        Self { server, secrets, onedrive }
    }

    async fn on(&self, verb: &str, at: &str, answer: ResponseTemplate) {
        Mock::given(method(verb)).and(path(at)).respond_with(answer).mount(&self.server).await;
    }

    /// Answers so only once, before what was set up already.
    async fn once(&self, verb: &str, at: &str, answer: ResponseTemplate) {
        let mock = Mock::given(method(verb)).and(path(at)).respond_with(answer);
        mock.up_to_n_times(1).with_priority(1).mount(&self.server).await;
    }

    async fn on_children(&self, item: &str, children: Value) {
        self.on("GET", &format!("/v1.0/drives/{DRIVE}/items/{item}/children"), ok(json!({"value": children}))).await;
    }

    async fn on_top(&self, children: Value) {
        self.on("GET", "/v1.0/me/drive/root", ok(folder("top", "root"))).await;
        self.on_children("top", children).await;
    }

    fn storage(&self, folder: &str, excluded: &[&str], shared: bool) -> OneDriveStorage {
        let excluded: Vec<_> = excluded.iter().map(|&folder| folder.to_owned()).collect();
        self.onedrive.storage(&AccountId(DRIVE.into()), folder, &excluded, shared)
    }

    async fn requests(&self, verb: &str) -> Vec<Request> {
        let requests = self.server.received_requests().await.unwrap();
        requests.into_iter().filter(|request| request.method.as_str() == verb).collect()
    }

    /// The only file in the account, and its storage.
    async fn one_file(&self, content: &[u8]) -> (OneDriveStorage, FileEntry) {
        let item = file("f1", "a.jpg", content);
        self.on_top(json!([item])).await;
        self.on("GET", &item_path("f1"), ok(item)).await;
        let storage = self.storage("", &[], false);
        let entry = list(&storage).await.unwrap().0.remove(0);
        (storage, entry)
    }
}

fn item_path(item: &str) -> String {
    format!("/v1.0/drives/{DRIVE}/items/{item}")
}

fn folder(id: &str, name: &str) -> Value {
    json!({"id": id, "name": name, "eTag": "\"x\"", "folder": {"childCount": 1},
        "parentReference": {"driveId": "D4648F06C91D9D3"}})
}

fn quick_xor(content: &[u8]) -> [u8; 20] {
    let mut sum = QuickXor::new();
    sum.update(content);
    sum.finish()
}

fn file(id: &str, name: &str, content: &[u8]) -> Value {
    use base64::Engine;
    let hash = base64::engine::general_purpose::STANDARD.encode(quick_xor(content));
    json!({"id": id, "name": name, "size": content.len(), "eTag": format!("\"{id},1\""),
        "file": {"mimeType": "image/jpeg", "hashes": {"quickXorHash": hash}},
        "fileSystemInfo": {"lastModifiedDateTime": "2024-07-01T10:00:00Z"},
        "lastModifiedDateTime": "2026-01-01T10:00:00.123Z",
        "parentReference": {"driveId": "D4648F06C91D9D3"}})
}

async fn list(storage: &OneDriveStorage) -> Result<(Vec<FileEntry>, Vec<Unchecked>)> {
    let found = Mutex::new((Vec::new(), Vec::new()));
    let result = storage
        .list(&|item| {
            let mut found = found.lock().unwrap();
            match item {
                Found::File(file) => found.0.push(file),
                Found::Unchecked(unchecked) => found.1.push(unchecked),
            }
        })
        .await;
    let (mut files, mut unchecked) = found.into_inner().unwrap();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    unchecked.sort_by(|a, b| a.path.cmp(&b.path));
    result.map(|()| (files, unchecked))
}

fn paths(files: &[FileEntry]) -> Vec<&str> {
    files.iter().map(|file| file.path.as_str()).collect()
}

fn unreadable(path: &str) -> Unchecked {
    Unchecked { path: path.into(), reason: Reason::Unreadable("Some reason (someCode, HTTP 403)".into()) }
}

// Signing in

fn parameter(url: &Url, name: &str) -> Option<String> {
    url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
}

/// What the browser requests after the user is done at Microsoft.
async fn come_back(sign_in: &Url, query: &str) {
    let url = format!("{}/?{query}", parameter(sign_in, "redirect_uri").unwrap()).replace("localhost", "127.0.0.1");
    reqwest::get(url).await.unwrap();
}

/// Signs in while the browser comes back with these queries. `STATE` stands
/// for the state of the sign-in.
async fn sign_in(cloud: &Cloud, access: Access, queries: &[&str]) -> Result<Account> {
    let sign_in = cloud.onedrive.sign_in(access, None).await?;
    let url = sign_in.url().clone();
    let state = parameter(&url, "state").unwrap();
    let finish = tokio::spawn(sign_in.finish());
    for query in queries {
        come_back(&url, &query.replace("STATE", &state)).await;
    }
    finish.await.unwrap()
}

async fn with_owner(cloud: &Cloud, drive: &str, kind: &str, user: Value) {
    let drive = json!({"id": drive, "driveType": kind});
    cloud.on("GET", "/v1.0/me/drive", ok(drive)).await;
    cloud.on("GET", "/v1.0/me", ok(user)).await;
}

#[tokio::test]
async fn signs_in_to_a_private_and_a_business_account() {
    let cloud = Cloud::signed_out().await;
    let token = "/login/common/oauth2/v2.0/token";
    with_owner(&cloud, "D4648F06C91D9D3", "personal", json!({"userPrincipalName": "ada@example.org"})).await;
    cloud.once("POST", token, tokens("access-1", "refresh-1", "Files.ReadWrite User.Read")).await;
    // A connection nobody uses and requests of others do not end the sign-in.
    let started = cloud.onedrive.sign_in(Access::Own, None).await.unwrap();
    let url = started.url().clone();
    assert_eq!(url.path(), "/login/common/oauth2/v2.0/authorize");
    assert_eq!(parameter(&url, "prompt").as_deref(), Some("select_account"));
    assert!(!parameter(&url, "scope").unwrap().contains(".All"));
    let port = Url::parse(&parameter(&url, "redirect_uri").unwrap()).unwrap().port().unwrap();
    let _idle = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let finish = tokio::spawn(started.finish());
    come_back(&url, "code=stolen&state=guessed").await;
    come_back(&url, "error=access_denied").await;
    let mut broken = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    broken.write_all(b"GET /?code=half").await.unwrap();
    drop(broken);
    come_back(&url, &format!("code=code-1&state={}", parameter(&url, "state").unwrap())).await;
    let private = finish.await.unwrap().unwrap();
    assert_eq!(
        private,
        Account {
            id: AccountId(DRIVE.into()),
            kind: AccountKind::Personal,
            email: "ada@example.org".into(),
            shared_access: false
        }
    );
    let sent = String::from_utf8(cloud.requests("POST").await[0].body.clone()).unwrap();
    assert!(sent.contains("code=code-1") && sent.contains("code_verifier=") && !sent.contains("secret"), "{sent}");

    let cloud = Cloud { server: MockServer::start().await, ..cloud };
    let cloud = Cloud { onedrive: onedrive(&cloud.server, cloud.secrets.clone()), ..cloud };
    let user = json!({"mail": "ada@firma.example", "userPrincipalName": "ada@firma.onmicrosoft.com"});
    with_owner(&cloud, "b!Xy-Z", "business", user).await;
    let scope = "https://graph.microsoft.com/Files.ReadWrite.All User.Read";
    cloud.on("POST", token, tokens("access-2", "refresh-2", scope)).await;
    let business = sign_in(&cloud, Access::Shared, &["code=code-2&state=STATE"]).await.unwrap();
    assert_eq!((business.kind, business.email.as_str()), (AccountKind::Business, "ada@firma.example"));
    assert!(business.shared_access);

    // Both stay signed in.
    assert_eq!(cloud.secrets.get(ENTRY).unwrap().as_deref(), Some("refresh-1"));
    assert_eq!(cloud.secrets.get("onedrive/b!Xy-Z").unwrap().as_deref(), Some("refresh-2"));
}

#[tokio::test]
async fn an_account_that_is_known_is_suggested() {
    let cloud = Cloud::signed_out().await;
    let started = cloud.onedrive.sign_in(Access::Own, Some("ada@example.org")).await.unwrap();
    assert_eq!(parameter(started.url(), "login_hint").as_deref(), Some("ada@example.org"));
    assert_eq!(parameter(started.url(), "prompt"), None);
}

#[tokio::test]
async fn a_sign_in_that_is_refused_says_why() {
    let cloud = Cloud::signed_out().await;
    let result = sign_in(&cloud, Access::Own, &["error=access_denied&error_description=no&state=STATE"]).await;
    assert!(matches!(result, Err(Error::Declined)), "{result:?}");

    let admin = "error=access_denied&error_description=AADSTS90094:+An+administrator+has+to&state=STATE";
    let Err(Error::AdminConsent(url)) = sign_in(&cloud, Access::Own, &[admin]).await else { panic!() };
    assert_eq!(url.path(), "/login/organizations/v2.0/adminconsent");
    assert_eq!(parameter(&url, "client_id").as_deref(), Some("app-1"));

    let refusal = json!({"error": "invalid_client", "error_description": "AADSTS7000218: Wrong app.\r\nTrace ID: 1"});
    cloud.on("POST", "/login/common/oauth2/v2.0/token", ResponseTemplate::new(400).set_body_json(refusal)).await;
    let result = sign_in(&cloud, Access::Own, &["code=code-1&state=STATE"]).await;
    let Err(Error::Refused(why)) = result else { panic!("{result:?}") };
    assert_eq!(why, "AADSTS7000218: Wrong app. (invalid_client)");
}

/// A keychain that is locked.
struct Locked;

impl SecretStore for Locked {
    fn get(&self, _: &str) -> Result<Option<String>> {
        Err(Error::Secrets("locked".into()))
    }

    fn set(&self, _: &str, _: &str) -> Result<()> {
        Err(Error::Secrets("locked".into()))
    }

    fn delete(&self, _: &str) -> Result<()> {
        Err(Error::Secrets("locked".into()))
    }
}

#[tokio::test]
async fn without_a_keychain_nobody_is_signed_in_or_out() {
    let cloud = Cloud::start().await;
    with_owner(&cloud, DRIVE, "personal", json!({})).await;
    let cloud = Cloud { onedrive: onedrive(&cloud.server, Arc::new(Locked)), ..cloud };
    let result = sign_in(&cloud, Access::Own, &["code=code-1&state=STATE"]).await;
    assert!(matches!(result, Err(Error::Secrets(_))), "{result:?}");
    let account = AccountId(DRIVE.into());
    // This says nothing about whether the account is signed in.
    assert!(matches!(cloud.onedrive.check(&account).await, Err(Error::Secrets(_))));
    assert!(matches!(cloud.onedrive.sign_out(&account).await, Err(Error::Secrets(_))));
}

// Staying signed in

#[tokio::test]
async fn an_expired_token_is_renewed_and_the_new_one_kept() {
    let cloud = Cloud::start().await;
    cloud.on_top(json!([])).await;
    let storage = cloud.storage("", &[], false);
    list(&storage).await.unwrap();
    assert_eq!(cloud.requests("POST").await.len(), 1, "one token for all requests");

    cloud.once("GET", "/v1.0/me/drive/root", failed(401)).await;
    cloud.once("POST", "/login/common/oauth2/v2.0/token", tokens("access-2", "refresh-2", "")).await;
    list(&storage).await.unwrap();
    assert_eq!(cloud.secrets.get(ENTRY).unwrap().as_deref(), Some("refresh-2"));
    let last = cloud.requests("GET").await.pop().unwrap();
    assert_eq!(last.headers["authorization"], "Bearer access-2");
}

#[tokio::test]
async fn an_account_that_microsoft_signed_out_says_so() {
    let cloud = Cloud::start().await;
    let account = AccountId(DRIVE.into());
    let refusal = ResponseTemplate::new(400).set_body_json(json!({"error": "invalid_grant"}));
    cloud.once("POST", "/login/common/oauth2/v2.0/token", refusal).await;
    assert!(matches!(cloud.onedrive.check(&account).await, Err(Error::SignedOut)));
    // It may be a mistake of Microsoft, so the next try asks again.
    cloud.onedrive.check(&account).await.unwrap();

    let nobody = AccountId("0000000000000001".into());
    assert!(matches!(cloud.onedrive.check(&nobody).await, Err(Error::SignedOut)));
}

#[tokio::test]
async fn signing_out_forgets_the_token_for_good() {
    let cloud = Cloud::start().await;
    cloud.on_top(json!([])).await;
    let account = AccountId(DRIVE.into());
    let storage = cloud.storage("", &[], false);
    list(&storage).await.unwrap();
    // A renewal is under way when the user signs out.
    let slow = tokens("access-2", "refresh-2", "").set_delay(Duration::from_secs(5));
    cloud.once("POST", "/login/common/oauth2/v2.0/token", slow).await;
    let started = std::time::Instant::now();
    let (check, sign_out) = tokio::join!(cloud.onedrive.check(&account), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        cloud.onedrive.sign_out(&account).await
    });
    assert!(matches!(check, Err(Error::SignedOut)), "{check:?}");
    sign_out.unwrap();
    assert!(started.elapsed() < Duration::from_secs(4), "signing out does not wait for the server");
    assert_eq!(cloud.secrets.get(ENTRY).unwrap(), None);
    // Also not for a search that still runs.
    assert!(matches!(list(&storage).await, Err(Error::SignedOut)));
    assert_eq!(cloud.secrets.get(ENTRY).unwrap(), None);
}

// Waiting

#[tokio::test]
async fn waits_when_onedrive_wants_a_break_and_goes_on() {
    let cloud = Cloud::start().await;
    cloud.on_top(json!([file("f1", "a.jpg", b"a")])).await;
    let busy = ResponseTemplate::new(429).insert_header("Retry-After", "1");
    cloud.once("GET", "/v1.0/me/drive/root", busy).await;
    cloud.once("GET", &format!("{}/children", item_path("top")), failed(503)).await;
    let started = std::time::Instant::now();
    let (files, unchecked) = list(&cloud.storage("", &[], false)).await.unwrap();
    assert!(started.elapsed() >= Duration::from_secs(1), "as long as it was asked to");
    assert_eq!((paths(&files), unchecked), (vec!["a.jpg"], vec![]));
}

/// Files that were not listed must not look as if they were missing.
#[tokio::test]
async fn a_list_that_breaks_off_is_an_error() {
    let cloud = Cloud::start().await;
    cloud.on_top(json!([file("f1", "a.jpg", b"a"), folder("d1", "2024")])).await;
    cloud.on("GET", &format!("{}/children", item_path("d1")), failed(500)).await;
    let result = list(&cloud.storage("", &[], false)).await;
    assert!(matches!(result, Err(Error::Offline(_))), "{result:?}");

    // Nobody listens there.
    let nowhere = Url::parse("http://127.0.0.1:1/").unwrap();
    let mut offline = OneDrive::new(App::at("app-1", nowhere.clone(), nowhere), cloud.secrets.clone()).unwrap();
    offline.patience = cloud.onedrive.patience;
    let storage = offline.storage(&AccountId(DRIVE.into()), "", &[], false);
    assert!(matches!(list(&storage).await, Err(Error::Offline(_))));

    let nonsense = Cloud::start().await;
    nonsense.on("GET", "/v1.0/me/drive/root", ok(folder("top", "root"))).await;
    nonsense.on("GET", &format!("{}/children", item_path("top")), ok(json!({"other": 1}))).await;
    assert!(matches!(list(&nonsense.storage("", &[], false)).await, Err(Error::Refused(_))));
}

// Listing

#[tokio::test]
async fn lists_all_files_below_a_folder() {
    let cloud = Cloud::start().await;
    // Names are put into the address as they are, whatever they contain.
    cloud.on("GET", "/v1.0/me/drive/root:/Fotos%20&%20Co/100%25%20%231", ok(folder("top", "100% #1"))).await;
    let children = format!("{}/children", item_path("top"));
    let more = format!("{}{children}2", cloud.server.uri());
    let first = json!({"value": [file("f1", "b.jpg", b"b"), folder("d1", "Harz")], "@odata.nextLink": more});
    cloud.on("GET", &children, ok(first)).await;
    cloud.on("GET", &format!("{children}2"), ok(json!({"value": [file("f2", "a.jpg", b"")]}))).await;
    cloud.on_children("d1", json!([file("f3", "b.jpg", b"b")])).await;
    let (files, unchecked) = list(&cloud.storage("/Fotos & Co/100% #1/", &[], false)).await.unwrap();
    assert_eq!((paths(&files), unchecked), (vec!["Harz/b.jpg", "a.jpg", "b.jpg"], vec![]));
    assert_eq!(files[0].checksum, files[2].checksum);
    assert_eq!(files[2].checksum, Some(Checksum::QuickXor(quick_xor(b"b"))));
    assert_eq!((files[2].size, files[2].version.as_str()), (1, "\"f1,1\""));
    // The date of the picture, not that of the upload.
    assert_eq!(files[2].modified, "2024-07-01T10:00:00Z".parse().unwrap());
    assert_eq!(files[2].id, format!("{DRIVE}/f1"));
    assert!(cloud.requests("DELETE").await.is_empty());
}

#[tokio::test]
async fn what_cannot_be_compared_is_listed_with_its_reason() {
    let cloud = Cloud::start().await;
    let mut no_checksum = file("f1", "neu.jpg", b"a");
    no_checksum["file"] = json!({});
    let mut odd_checksum = file("f2", "odd.jpg", b"a");
    odd_checksum["file"]["hashes"]["quickXorHash"] = json!("AAAA");
    let mut no_version = file("f3", "ohne.jpg", b"a");
    no_version.as_object_mut().unwrap().remove("eTag");
    let mut notebook = folder("p1", "Notizen");
    notebook["package"] = json!({"type": "oneNote"});
    let mut empty = file("f4", "leer.jpg", b"");
    empty["file"] = json!({});
    cloud
        .on_top(json!([
            no_checksum,
            odd_checksum,
            no_version,
            notebook,
            empty,
            folder("d1", "Tresor"),
            folder("d2", "weg"),
            folder("d3", "Bildschirmfotos"),
            file("f5", "../../x.jpg", b"a"),
            file("f6", "..", b"a"),
        ]))
        .await;
    cloud.on("GET", &format!("{}/children", item_path("d1")), failed(403)).await;
    cloud.on("GET", &format!("{}/children", item_path("d2")), failed(404)).await;
    let (files, unchecked) = list(&cloud.storage("", &["bildschirmfotos"], false)).await.unwrap();
    assert_eq!(paths(&files), ["leer.jpg"], "an empty file needs no checksum from OneDrive");
    let expected = [
        Unchecked { path: "..".into(), reason: Reason::Name },
        Unchecked { path: "../../x.jpg".into(), reason: Reason::Name },
        Unchecked { path: "Bildschirmfotos".into(), reason: Reason::Excluded },
        Unchecked { path: "Notizen".into(), reason: Reason::NoChecksum },
        unreadable("Tresor"),
        Unchecked { path: "neu.jpg".into(), reason: Reason::NoChecksum },
        Unchecked { path: "odd.jpg".into(), reason: Reason::NoChecksum },
        Unchecked { path: "ohne.jpg".into(), reason: Reason::Unreadable("OneDrive does not say its version".into()) },
        Unchecked { path: "weg".into(), reason: Reason::Changed },
    ];
    assert_eq!(unchecked, expected);
}

#[tokio::test]
async fn a_folder_that_is_not_there_is_an_error() {
    let cloud = Cloud::start().await;
    cloud.on("GET", "/v1.0/me/drive/root:/a.jpg", ok(file("f1", "a.jpg", b"a"))).await;
    for folder in ["Fotos", "a.jpg", "Fotos/../Fotos"] {
        let result = list(&cloud.storage(folder, &[], false)).await;
        assert!(matches!(&result, Err(Error::Gone(gone)) if gone == folder), "{result:?}");
    }
}

/// The address of the next page comes from the server, and whoever gets the
/// request also gets the token.
#[tokio::test]
async fn the_token_only_goes_to_graph() {
    let (cloud, other) = (Cloud::start().await, MockServer::start().await);
    Mock::given(any()).respond_with(ok(json!({"value": []}))).mount(&other).await;
    cloud.on("GET", "/v1.0/me/drive/root", ok(folder("top", "root"))).await;
    let page = json!({"value": [], "@odata.nextLink": format!("{}/more", other.uri())});
    cloud.on("GET", &format!("{}/children", item_path("top")), ok(page)).await;
    assert!(matches!(list(&cloud.storage("", &[], false)).await, Err(Error::Refused(_))));
    assert!(other.received_requests().await.unwrap().is_empty());
}

fn shortcut(name: &str, drive: &str, item: &str, facet: &str) -> Value {
    json!({"id": format!("link-{item}"), "name": name, "parentReference": {"driveId": DRIVE},
        "remoteItem": {"id": item, "parentReference": {"driveId": drive}, facet: {}}})
}

#[tokio::test]
async fn shared_folders_are_only_searched_on_request() {
    let cloud = Cloud::start().await;
    cloud
        .on_top(json!([
            file("f1", "a.jpg", b"a"),
            shortcut("Familie", "b!Other", "s1", "folder"),
            // Leads into the folder above, which is searched once.
            shortcut("Harz", "b!Other", "s2", "folder"),
            shortcut("b.jpg", "b!Other", "s3", "file"),
        ]))
        .await;
    let theirs = |mut item: Value| {
        item["parentReference"]["driveId"] = json!("b!Other");
        item
    };
    let at = |item: &str| format!("/v1.0/drives/b!Other/items/{item}");
    let inside = json!({"value": [theirs(folder("s2", "Harz")), theirs(file("s4", "c.jpg", b"c"))]});
    cloud.on("GET", &format!("{}/children", at("s1")), ok(inside)).await;
    let harz = json!({"value": [theirs(file("s5", "d.jpg", b"d"))]});
    cloud.on("GET", &format!("{}/children", at("s2")), ok(harz)).await;
    cloud.on("GET", &at("s3"), ok(theirs(file("s3", "b.jpg", b"b")))).await;

    let (files, unchecked) = list(&cloud.storage("", &[], false)).await.unwrap();
    assert_eq!(paths(&files), ["a.jpg"]);
    let left_out = ["Familie", "Harz", "b.jpg"].map(|path| Unchecked { path: path.into(), reason: Reason::Shared });
    assert_eq!(unchecked, left_out);

    let storage = cloud.storage("", &[], true);
    let (files, unchecked) = list(&storage).await.unwrap();
    assert_eq!(unchecked, []);
    assert_eq!(files.len(), 4, "nothing twice: {:?}", paths(&files));
    let own: Vec<_> = files.iter().filter(|file| !storage.shared(file)).map(FileEntry::name).collect();
    assert_eq!(own, ["a.jpg"]);
}

#[tokio::test]
async fn the_folders_to_choose_from() {
    let cloud = Cloud::start().await;
    cloud
        .on_top(json!([
            folder("d1", "musik"),
            folder("d2", "Bilder"),
            file("f1", "a.jpg", b"a"),
            shortcut("Familie", "b!Other", "s1", "folder")
        ]))
        .await;
    let account = AccountId(DRIVE.into());
    assert_eq!(cloud.onedrive.folders(&account, "").await.unwrap(), ["Bilder", "musik"]);
    assert!(matches!(cloud.onedrive.folders(&account, "weg").await, Err(Error::Gone(_))));
}

#[tokio::test]
async fn only_own_folders_can_be_searched() {
    let cloud = Cloud::start().await;
    cloud.on_top(json!([])).await;
    let items = [
        ("Bilder", folder("d1", "Bilder")),
        ("a.jpg", file("f1", "a.jpg", b"a")),
        ("Familie", shortcut("Familie", "b!Other", "s1", "folder")),
    ];
    for (name, item) in items {
        cloud.on("GET", &format!("/v1.0/me/drive/root:/{name}"), ok(item)).await;
    }
    let account = AccountId(DRIVE.into());
    for (path, expected) in [("", true), ("Bilder", true), ("a.jpg", false), ("Familie", false)] {
        assert_eq!(cloud.onedrive.is_folder(&account, path).await.unwrap(), expected, "{path}");
    }
    for path in ["weg", "Bilder/.."] {
        assert!(matches!(cloud.onedrive.is_folder(&account, path).await, Err(Error::Gone(_))), "{path}");
    }
}

// Before deleting, and deleting

#[tokio::test]
async fn a_file_goes_to_the_trash_with_the_version_it_was_found_as() {
    let cloud = Cloud::start().await;
    let (storage, entry) = cloud.one_file(b"a").await;
    storage.verify(&entry).await.unwrap();
    cloud.once("DELETE", &item_path("f1"), ResponseTemplate::new(204)).await;
    storage.trash(&entry).await.unwrap();
    let requests = cloud.requests("DELETE").await;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].headers["if-match"], "\"f1,1\"");
    // There is no way around the trash.
    assert!(matches!(storage.delete_forever(&entry).await, Err(Error::Refused(_))));
    assert!(cloud.requests("POST").await.iter().all(|request| !request.url.path().contains("permanentDelete")));
}

#[tokio::test]
async fn a_file_that_changed_since_it_was_found_stays() {
    let changes: [fn(&mut Value); 3] = [
        |item| item["eTag"] = json!("\"f1,2\""),
        |item| item["size"] = json!(2),
        |item| item["file"]["hashes"]["quickXorHash"] = json!("AAAAAAAAAAAAAAAAAAAAAAAAAAA="),
    ];
    for change in changes {
        let cloud = Cloud::start().await;
        let (storage, entry) = cloud.one_file(b"a").await;
        let mut changed = file("f1", "a.jpg", b"a");
        change(&mut changed);
        let mock = Mock::given(method("GET")).and(path(item_path("f1"))).respond_with(ok(changed));
        mock.with_priority(1).mount(&cloud.server).await;
        assert!(matches!(storage.verify(&entry).await, Err(Error::Changed(_))));
        for kind in [ChecksumKind::QuickXor, ChecksumKind::Blake3] {
            assert!(matches!(storage.checksum(&entry, kind).await, Err(Error::Changed(_))));
        }
        assert!(matches!(storage.trash(&entry).await, Err(Error::Changed(_))));
        assert!(cloud.requests("DELETE").await.is_empty());
    }
}

#[tokio::test]
async fn a_file_that_changes_at_the_last_moment_stays() {
    let cloud = Cloud::start().await;
    let (storage, entry) = cloud.one_file(b"a").await;
    cloud.once("DELETE", &item_path("f1"), failed(412)).await;
    assert!(matches!(storage.trash(&entry).await, Err(Error::Changed(_))));
    cloud.once("DELETE", &item_path("f1"), failed(423)).await;
    let result = storage.trash(&entry).await;
    assert!(matches!(&result, Err(Error::Refused(why)) if why.contains("Some reason")), "{result:?}");
}

#[tokio::test]
async fn a_file_that_is_gone_is_not_deleted_twice() {
    let cloud = Cloud::start().await;
    let (storage, entry) = cloud.one_file(b"a").await;
    // The answer gets lost, but OneDrive deleted the file.
    let gone = Arc::new(AtomicUsize::new(0));
    let deleted = gone.clone();
    let mock = Mock::given(method("DELETE")).respond_with(move |_: &Request| {
        deleted.fetch_add(1, Ordering::Relaxed);
        failed(504)
    });
    mock.mount(&cloud.server).await;
    let deleted = gone.clone();
    let mock = Mock::given(method("GET")).and(path(item_path("f1"))).respond_with(move |_: &Request| {
        if deleted.load(Ordering::Relaxed) == 0 { ok(file("f1", "a.jpg", b"a")) } else { failed(404) }
    });
    mock.with_priority(1).mount(&cloud.server).await;
    storage.trash(&entry).await.unwrap();
    assert_eq!(gone.load(Ordering::Relaxed), 1);

    // Somebody else did it: that is no success of this storage.
    assert!(matches!(storage.trash(&entry).await, Err(Error::Gone(_))));
    assert!(matches!(storage.verify(&entry).await, Err(Error::Gone(_))));
}

#[tokio::test]
async fn deleting_gives_up_after_a_while() {
    let cloud = Cloud::start().await;
    let (storage, entry) = cloud.one_file(b"a").await;
    cloud.on("DELETE", &item_path("f1"), failed(503)).await;
    assert!(matches!(storage.trash(&entry).await, Err(Error::Offline(_))));
    assert_eq!(cloud.requests("DELETE").await.len(), 3);
}

// Downloading to compare

/// The download comes from another server, as with the real OneDrive.
async fn with_download(cloud: &Cloud, answer: ResponseTemplate) -> MockServer {
    let store = MockServer::start().await;
    Mock::given(any()).respond_with(answer).mount(&store).await;
    let to = ResponseTemplate::new(302).insert_header("Location", format!("{}/file", store.uri()));
    cloud.on("GET", &format!("{}/content", item_path("f1")), to).await;
    store
}

#[tokio::test]
async fn a_thorough_check_downloads_the_file() {
    let cloud = Cloud::start().await;
    let content = vec![7; 300_000];
    let (storage, entry) = cloud.one_file(&content).await;
    let checksum = storage.checksum(&entry, ChecksumKind::QuickXor).await.unwrap();
    assert_eq!(checksum, Checksum::QuickXor(quick_xor(&content)));
    let store = with_download(&cloud, ResponseTemplate::new(200).set_body_bytes(content.clone())).await;
    let checksum = storage.checksum(&entry, ChecksumKind::Blake3).await.unwrap();
    assert_eq!(checksum, Checksum::Blake3(blake3::hash(&content).into()));
    let downloads = store.received_requests().await.unwrap();
    assert_eq!(downloads.len(), 1, "the quick check downloads nothing");
    assert!(!downloads[0].headers.contains_key("authorization"), "the token stays with Graph");
}

/// OneDrive hands out only the still picture of a Live Photo.
#[tokio::test]
async fn a_download_that_is_not_the_whole_file_is_no_match() {
    let cloud = Cloud::start().await;
    let (storage, entry) = cloud.one_file(b"picture and video").await;
    let _store = with_download(&cloud, ResponseTemplate::new(200).set_body_bytes("picture")).await;
    assert!(matches!(storage.checksum(&entry, ChecksumKind::Blake3).await, Err(Error::NotWhole(_))));
}

#[tokio::test]
async fn a_download_that_breaks_off_starts_again() {
    let cloud = Cloud::start().await;
    let (storage, entry) = cloud.one_file(b"0123456789").await;
    // Sends half of the file the first time.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let to = format!("http://{}/file", listener.local_addr().unwrap());
    tokio::spawn(async move {
        for sent in [&b"01234"[..], b"0123456789"] {
            let (mut stream, _) = listener.accept().await.unwrap();
            tokio::io::AsyncReadExt::read(&mut stream, &mut [0; 4096]).await.unwrap();
            stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 10\r\n\r\n").await.unwrap();
            stream.write_all(sent).await.unwrap();
        }
    });
    let redirect = ResponseTemplate::new(302).insert_header("Location", to);
    cloud.on("GET", &format!("{}/content", item_path("f1")), redirect).await;
    let checksum = storage.checksum(&entry, ChecksumKind::Blake3).await.unwrap();
    assert_eq!(checksum, Checksum::Blake3(blake3::hash(b"0123456789").into()));
}

// Creating files

/// An account that takes in files, in the folder `Bilder`. What does not work
/// is set up in front of it.
struct Uploads {
    cloud: Cloud,
    /// Another server, as with the real OneDrive.
    store: MockServer,
    /// What arrived so far.
    received: Arc<Mutex<Vec<u8>>>,
}

const MODIFIED: &str = "2024-07-01T10:00:00Z";

fn new_file(path: &str) -> NewFile {
    NewFile { path: path.into(), modified: MODIFIED.parse().unwrap(), work: "work-1".into() }
}

fn content(bytes: &[u8]) -> Content {
    use std::io::Write;
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    Content::new(file, bytes.len() as u64, |_| Ok(()))
}

/// The first byte of a piece, its last one, and the size of the file.
fn range(request: &Request) -> (usize, usize, usize) {
    let range = request.headers["content-range"].to_str().unwrap().strip_prefix("bytes ").unwrap();
    let (range, size) = range.split_once('/').unwrap();
    let (start, end) = range.split_once('-').unwrap();
    (start.parse().unwrap(), end.parse().unwrap(), size.parse().unwrap())
}

impl Uploads {
    async fn start() -> Self {
        let uploads = Self { cloud: Cloud::start().await, store: MockServer::start().await, received: Arc::default() };
        let cloud = &uploads.cloud;
        cloud.on("GET", "/v1.0/me/drive/root:/Bilder", ok(folder("d1", "Bilder"))).await;
        cloud.on("GET", &item_path("d1:/a.jpg"), failed(404)).await;
        let session = json!({"uploadUrl": format!("{}/upload?key=secret", uploads.store.uri())});
        cloud.on("POST", &item_path("d1:/a.jpg:/createUploadSession"), ok(session)).await;
        let received = uploads.received.clone();
        let take = move |request: &Request| {
            let mut received = received.lock().unwrap();
            let (start, end, size) = range(request);
            if start != received.len() || end - start + 1 != request.body.len() {
                return failed(416);
            }
            received.extend(&request.body);
            if received.len() < size {
                ResponseTemplate::new(202)
                    .set_body_json(json!({"nextExpectedRanges": [format!("{}-", received.len())]}))
            } else {
                ResponseTemplate::new(201).set_body_json(file("n1", "a.jpg", &received))
            }
        };
        Mock::given(method("PUT")).respond_with(take).mount(&uploads.store).await;
        let received = uploads.received.clone();
        let status =
            move |_: &Request| ok(json!({"nextExpectedRanges": [format!("{}-", received.lock().unwrap().len())]}));
        Mock::given(method("GET")).respond_with(status).mount(&uploads.store).await;
        Mock::given(method("DELETE")).respond_with(ResponseTemplate::new(204)).mount(&uploads.store).await;
        uploads
    }

    fn storage(&self) -> OneDriveStorage {
        self.cloud.storage("Bilder", &[], false)
    }

    async fn create(&self, bytes: &[u8]) -> Result<FileEntry> {
        self.storage().create(&new_file("a.jpg"), &content(bytes)).await
    }

    /// Answers the next piece so.
    async fn once(&self, answer: ResponseTemplate) {
        let mock = Mock::given(method("PUT")).respond_with(answer);
        mock.up_to_n_times(1).with_priority(1).mount(&self.store).await;
    }

    /// How often something was asked of the server for uploads. Waits for
    /// what goes on in the background.
    async fn asked(&self, verb: &str, expected: usize) -> usize {
        for _ in 0..200 {
            if self.count(verb).await >= expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        self.count(verb).await
    }

    async fn count(&self, verb: &str) -> usize {
        let requests = self.store.received_requests().await.unwrap();
        requests.iter().filter(|request| request.method.as_str() == verb).count()
    }
}

/// Too large for one piece.
fn large() -> Vec<u8> {
    (0..12_000_000_u32).map(|i| (i % 251) as u8).collect()
}

#[tokio::test]
async fn a_new_file_goes_up_in_pieces_and_keeps_its_date() {
    let uploads = Uploads::start().await;
    let storage = uploads.storage();
    let entry = storage.create(&new_file("a.jpg"), &content(&large())).await.unwrap();
    assert_eq!(*uploads.received.lock().unwrap(), large());
    assert_eq!((&entry.path[..], entry.size, &entry.modified.to_string()[..]), ("a.jpg", 12_000_000, MODIFIED));
    let pieces = uploads.store.received_requests().await.unwrap();
    let ranges: Vec<_> = pieces.iter().map(range).collect();
    assert_eq!(ranges.len(), 3);
    assert!(ranges[..2].iter().all(|(start, end, _)| (end + 1 - start) % (320 * 1024) == 0), "{ranges:?}");
    assert!(pieces.iter().all(|request| !request.headers.contains_key("authorization")), "the token stays with Graph");
    let sessions = uploads.cloud.requests("POST").await;
    let asked: Value = serde_json::from_slice(&sessions.last().unwrap().body).unwrap();
    assert_eq!(asked["item"]["@microsoft.graph.conflictBehavior"], "fail");
    assert_eq!(asked["item"]["fileSystemInfo"]["lastModifiedDateTime"], MODIFIED);
    assert_eq!(uploads.count("DELETE").await, 0);

    // OneDrive still works on the file, which makes another version of it.
    let mut later = file("n1", "a.jpg", &large());
    later["eTag"] = json!("\"n1,2\"");
    uploads.cloud.on("GET", &item_path("n1"), ok(later)).await;
    storage.verify(&entry).await.unwrap();
    // Anybody else has to take it for changed.
    assert!(matches!(uploads.storage().verify(&entry).await, Err(Error::Changed(_))));
}

#[tokio::test]
async fn an_upload_goes_on_where_it_broke_off() {
    let uploads = Uploads::start().await;
    // The first piece does not get through, and asking for the state shows it.
    uploads.once(failed(503)).await;
    uploads.create(&large()).await.unwrap();
    assert_eq!(*uploads.received.lock().unwrap(), large());
    assert_eq!((uploads.count("PUT").await, uploads.count("GET").await), (4, 1));
    assert_eq!(uploads.cloud.requests("POST").await.len(), 2, "one token and one session");
}

#[tokio::test]
async fn a_piece_that_arrived_without_an_answer_is_not_sent_again() {
    let uploads = Uploads::start().await;
    let received = uploads.received.clone();
    let mock = Mock::given(method("PUT")).respond_with(move |request: &Request| {
        received.lock().unwrap().extend(&request.body);
        failed(504)
    });
    mock.up_to_n_times(1).with_priority(1).mount(&uploads.store).await;
    uploads.create(&large()).await.unwrap();
    assert_eq!(*uploads.received.lock().unwrap(), large());
    assert_eq!(uploads.count("PUT").await, 3);
}

/// The file is there, but the answer that says so got lost.
#[tokio::test]
async fn a_file_that_arrived_without_an_answer_is_found() {
    let uploads = Uploads::start().await;
    let done = Arc::new(AtomicUsize::new(0));
    let is_done = done.clone();
    let mock = Mock::given(method("PUT")).respond_with(move |_: &Request| {
        is_done.fetch_add(1, Ordering::Relaxed);
        failed(504)
    });
    mock.with_priority(1).mount(&uploads.store).await;
    Mock::given(method("GET")).respond_with(failed(404)).with_priority(1).mount(&uploads.store).await;
    let mock = Mock::given(method("GET")).and(path(item_path("d1:/a.jpg"))).respond_with(move |_: &Request| {
        if done.load(Ordering::Relaxed) == 0 { failed(404) } else { ok(file("n1", "a.jpg", b"new")) }
    });
    mock.with_priority(1).mount(&uploads.cloud.server).await;
    assert!(uploads.create(b"new").await.unwrap().id.ends_with("/n1"));
    assert_eq!(uploads.count("PUT").await, 1);
}

#[tokio::test]
async fn a_new_file_never_overwrites_another_in_onedrive() {
    for there in [file("o1", "a.jpg", b"old"), file("o1", "a.jpg", b"longer"), folder("o1", "a.jpg")] {
        let uploads = Uploads::start().await;
        uploads.cloud.once("GET", &item_path("d1:/a.jpg"), ok(there)).await;
        assert!(matches!(uploads.create(b"new").await, Err(Error::Taken(_))));
        assert_eq!(uploads.count("PUT").await, 0);
    }
    // One with the very same content is what was wanted.
    let uploads = Uploads::start().await;
    uploads.cloud.once("GET", &item_path("d1:/a.jpg"), ok(file("o1", "a.jpg", b"new"))).await;
    assert!(uploads.create(b"new").await.unwrap().id.ends_with("/o1"));
    assert_eq!(uploads.count("PUT").await, 0);
}

/// Somebody takes the name while the file goes up.
#[tokio::test]
async fn a_name_that_is_taken_during_the_upload_is_not_overwritten() {
    let uploads = Uploads::start().await;
    uploads.once(failed(409)).await;
    uploads.cloud.once("GET", &item_path("d1:/a.jpg"), failed(404)).await;
    let mock = Mock::given(method("GET")).and(path(item_path("d1:/a.jpg")));
    mock.respond_with(ok(file("o1", "a.jpg", b"old"))).with_priority(2).mount(&uploads.cloud.server).await;
    assert!(matches!(uploads.create(b"new").await, Err(Error::Taken(_))));
    assert_eq!(uploads.asked("DELETE", 1).await, 1, "what arrived is thrown away");
}

#[tokio::test]
async fn an_account_without_space_says_so() {
    let uploads = Uploads::start().await;
    uploads.once(failed(507)).await;
    assert!(matches!(uploads.create(b"new").await, Err(Error::Full(_))));
    let uploads = Uploads::start().await;
    uploads.cloud.once("POST", &item_path("d1:/a.jpg:/createUploadSession"), failed(507)).await;
    assert!(matches!(uploads.create(b"new").await, Err(Error::Full(_))));
}

#[tokio::test]
async fn without_a_connection_the_upload_gives_up_and_names_no_key() {
    let uploads = Uploads::start().await;
    Mock::given(method("PUT")).respond_with(failed(503)).with_priority(1).mount(&uploads.store).await;
    let error = uploads.create(b"new").await.unwrap_err();
    assert!(matches!(error, Error::Offline(_)), "{error:?}");
    assert!(!format!("{error:?}").contains("secret"), "{error:?}");
}

/// SharePoint writes something into Office documents.
#[tokio::test]
async fn a_file_that_onedrive_changes_is_no_copy() {
    let uploads = Uploads::start().await;
    uploads.once(ResponseTemplate::new(201).set_body_json(file("n1", "a.jpg", b"new and more"))).await;
    assert!(matches!(uploads.create(b"new").await, Err(Error::Altered(_))));
}

#[tokio::test]
async fn a_date_that_onedrive_did_not_keep_is_set_again() {
    let uploads = Uploads::start().await;
    let mut wrong = file("n1", "a.jpg", b"new");
    wrong["fileSystemInfo"]["lastModifiedDateTime"] = json!("2026-01-01T10:00:00Z");
    uploads.once(ResponseTemplate::new(201).set_body_json(wrong)).await;
    let mut right = file("n1", "a.jpg", b"new");
    right["eTag"] = json!("\"n1,2\"");
    uploads.cloud.on("PATCH", &item_path("n1"), ok(right)).await;
    let entry = uploads.create(b"new").await.unwrap();
    assert_eq!((&entry.modified.to_string()[..], &entry.version[..]), (MODIFIED, "\"n1,2\""));
    let asked = uploads.cloud.requests("PATCH").await.remove(0);
    assert_eq!(asked.headers["if-match"], "\"n1,1\"");
}

#[tokio::test]
async fn an_upload_that_is_called_off_is_thrown_away() {
    let uploads = Uploads::start().await;
    uploads.once(ResponseTemplate::new(202).set_delay(Duration::from_secs(60))).await;
    let (storage, new, content) = (uploads.storage(), new_file("a.jpg"), content(b"new"));
    tokio::select! {
        result = storage.create(&new, &content) => panic!("{result:?}"),
        asked = uploads.asked("PUT", 1) => assert_eq!(asked, 1),
    }
    assert_eq!(uploads.asked("DELETE", 1).await, 1);
}

#[tokio::test]
async fn folders_for_new_files_are_created_once() {
    let uploads = Uploads::start().await;
    let cloud = &uploads.cloud;
    cloud.on("GET", &item_path("d1:/Neu"), failed(404)).await;
    cloud.on("POST", &item_path("d1/children"), ResponseTemplate::new(201).set_body_json(folder("d2", "Neu"))).await;
    // Somebody else is faster with this one.
    cloud.once("GET", &item_path("d2:/Harz"), failed(404)).await;
    cloud.on("GET", &item_path("d2:/Harz"), ok(folder("d3", "Harz"))).await;
    cloud.on("POST", &item_path("d2/children"), failed(409)).await;
    let session = json!({"uploadUrl": format!("{}/upload", uploads.store.uri())});
    cloud.on("POST", &item_path("d3:/a.jpg:/createUploadSession"), ok(session)).await;
    cloud.once("GET", &item_path("d3:/a.jpg"), failed(404)).await;
    let storage = uploads.storage();
    let entry = storage.create(&new_file("Neu/Harz/a.jpg"), &content(b"new")).await.unwrap();
    assert_eq!(entry.path, "Neu/Harz/a.jpg");
    // The next file needs nothing of that.
    let before = cloud.server.received_requests().await.unwrap().len();
    cloud.on("GET", &item_path("d3:/b.jpg"), ok(file("n2", "b.jpg", b"b"))).await;
    storage.create(&new_file("Neu/Harz/b.jpg"), &content(b"b")).await.unwrap();
    assert_eq!(cloud.server.received_requests().await.unwrap().len(), before + 1);

    for path in ["../a.jpg", "Neu/../a.jpg", "Neu/..", "a:b/c.jpg"] {
        let result = storage.create(&new_file(path), &content(b"new")).await;
        assert!(matches!(result, Err(Error::Refused(_))), "{path}: {result:?}");
    }
}

#[tokio::test]
async fn nothing_goes_into_a_shared_folder_that_is_left_out() {
    let uploads = Uploads::start().await;
    uploads.cloud.on("GET", &item_path("d1:/Familie"), ok(shortcut("Familie", "b!Other", "s1", "folder"))).await;
    let result = uploads.storage().create(&new_file("Familie/a.jpg"), &content(b"new")).await;
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
    // With shared folders, it goes there.
    let theirs = |item: &str| format!("/v1.0/drives/b!Other/items/{item}");
    let mut there = file("n1", "a.jpg", b"new");
    there["parentReference"]["driveId"] = json!("b!Other");
    uploads.cloud.on("GET", &theirs("s1:/a.jpg"), ok(there)).await;
    let storage = uploads.cloud.storage("Bilder", &[], true);
    let entry = storage.create(&new_file("Familie/a.jpg"), &content(b"new")).await.unwrap();
    assert!(storage.shared(&entry));
}

#[tokio::test]
async fn a_download_for_a_copy_is_whole_or_an_error() {
    let folder = tempfile::tempdir().unwrap();
    let cloud = Cloud::start().await;
    let bytes = vec![7; 300_000];
    let (storage, entry) = cloud.one_file(&bytes).await;
    let _store = with_download(&cloud, ResponseTemplate::new(200).set_body_bytes(bytes.clone())).await;
    let content = storage.content(&entry, folder.path()).await.unwrap();
    assert_eq!(content.sums(&|| false).unwrap().quick_xor, quick_xor(&bytes));
    // Windows lists a temporary file until it is closed.
    drop(content);

    // The still picture of a Live Photo.
    let cloud = Cloud::start().await;
    let (storage, entry) = cloud.one_file(b"picture and video").await;
    let _store = with_download(&cloud, ResponseTemplate::new(200).set_body_bytes("picture")).await;
    let result = storage.content(&entry, folder.path()).await.map(|content| content.size());
    assert!(matches!(result, Err(Error::NotWhole(_))), "{result:?}");
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0, "nothing stays on this computer");
}

// Pictures

fn thumbnail(size: &str) -> String {
    format!("{}/thumbnails/0/{size}/content", item_path("f1"))
}

fn png(width: u32) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_bytes(crate::picture::samples::png(width, 10, [1, 2, 3]))
}

#[tokio::test]
async fn pictures_come_from_onedrive_without_a_download() {
    let cloud = Cloud::start().await;
    let (storage, file) = cloud.one_file(b"sand").await;
    // The picture itself is at an address that needs no token, and on another
    // server that must not get it.
    let elsewhere = MockServer::start().await;
    Mock::given(path("/picture")).respond_with(png(20)).mount(&elsewhere).await;
    let there = format!("{}/picture", elsewhere.uri()).replace("127.0.0.1", "localhost");
    cloud.on("GET", &thumbnail("medium"), ResponseTemplate::new(302).insert_header("Location", there)).await;
    cloud.on("GET", &thumbnail("c1600x1600"), png(1200)).await;
    let small = storage.picture(&file, PictureSize::Small).await.unwrap();
    assert_eq!((small.width, small.height), (20, 10));
    let asked = elsewhere.received_requests().await.unwrap();
    assert!(asked.iter().all(|request| !request.headers.contains_key("authorization")));
    assert_eq!(storage.picture(&file, PictureSize::Large).await.unwrap().width, 1200);
    let content = format!("{}/content", item_path("f1"));
    assert!(cloud.requests("GET").await.iter().all(|request| request.url.path() != content));
}

#[tokio::test]
async fn a_smaller_picture_does_where_onedrive_has_no_other() {
    let cloud = Cloud::start().await;
    let (storage, file) = cloud.one_file(b"sand").await;
    let picture = async || storage.picture(&file, PictureSize::Large).await;
    let result = picture().await;
    assert!(matches!(result, Err(Error::NoPicture(_))), "{result:?}");
    cloud.on("GET", &thumbnail("c1600x1600"), failed(400)).await;
    cloud.on("GET", &thumbnail("large"), png(800)).await;
    assert_eq!(picture().await.unwrap().width, 800);
    // A break in between is waited for, as everywhere.
    cloud.once("GET", &thumbnail("large"), failed(503)).await;
    assert_eq!(picture().await.unwrap().width, 800);

    // A file that is another one by now is not shown as the one that was found.
    let changed = self::file("f1", "a.jpg", b"snow");
    cloud.once("GET", &item_path("f1"), ok(changed)).await;
    let result = picture().await;
    assert!(matches!(result, Err(Error::Changed(_))), "{result:?}");
}

#[tokio::test]
async fn a_refused_or_broken_picture_is_no_picture() {
    let cloud = Cloud::start().await;
    let (storage, file) = cloud.one_file(b"sand").await;
    cloud.on("GET", &thumbnail("medium"), ResponseTemplate::new(200).set_body_string("<html>")).await;
    let result = storage.picture(&file, PictureSize::Small).await;
    assert!(matches!(result, Err(Error::NoPicture(_))), "{result:?}");
    cloud.once("GET", &thumbnail("medium"), failed(403)).await;
    let result = storage.picture(&file, PictureSize::Small).await;
    assert!(matches!(&result, Err(Error::Refused(why)) if why.contains("Some reason")), "{result:?}");
}
