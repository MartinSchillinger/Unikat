//! Not with the unit tests: the crash here would end up in the crash reports
//! that those of the log look at.

use std::time::Duration;

use tokio::sync::oneshot;
use unikat_core::{Error, Result};
use unikat_desktop::background::run;

#[tokio::test]
async fn a_crash_is_an_error_like_any_other() {
    let result = run::<()>(async { panic!("test crash") }).await;
    assert!(matches!(result, Err(Error::Internal(_))), "{result:?}");
}

#[tokio::test]
async fn dropped_work_is_called_off() {
    let (sender, ended) = oneshot::channel::<()>();
    drop(run(async move {
        let _sender = sender;
        std::future::pending::<Result<()>>().await
    }));
    let ended = tokio::time::timeout(Duration::from_secs(10), ended).await;
    assert!(ended.expect("the work goes on").is_err());
}
