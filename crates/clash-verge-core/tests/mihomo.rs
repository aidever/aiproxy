//! Run without a display: VERGE_TEST_MIHOMO=/absolute/mihomo cargo test -p clash-verge-core --test mihomo -- --ignored
use anyhow::{Context, Result};
use clash_verge_core::{ConfigService, Options};
use std::{
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::sleep,
};

#[tokio::test]
#[ignore = "requires a real Mihomo executable"]
async fn preview_publish_stale_undo_and_restart() -> Result<()> {
    let mihomo = PathBuf::from(std::env::var_os("VERGE_TEST_MIHOMO").context("set VERGE_TEST_MIHOMO")?);
    let dir = tempfile::tempdir()?;
    let profile = dir.path().join("fixture.yaml");
    std::fs::write(
        &profile,
        r#"mode: rule
rules:
  - MATCH,REJECT
"#,
    )?;
    let origin = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = origin.local_addr()?.port();
    let origin_task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = origin.accept().await {
            tokio::spawn(async move {
                let mut buffer = [0; 1024];
                let _ = socket.read(&mut buffer).await;
                let _ = socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nverge-e2e")
                    .await;
            });
        }
    });
    let control = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mixed = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let (control_port, mixed_port) = (control.local_addr()?.port(), mixed.local_addr()?.port());
    drop(control);
    drop(mixed);
    let options = || Options {
        mihomo: mihomo.clone(),
        profile: profile.clone(),
        state: dir.path().join("state"),
        control_port,
        mixed_port,
    };
    let core = ConfigService::start(options()).await?;
    let via = reqwest::Client::builder()
        .no_proxy()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{mixed_port}"))?)
        .timeout(Duration::from_secs(2))
        .build()?;
    let fetch = || async {
        match via.get(format!("http://127.0.0.1:{port}/")).send().await {
            Ok(res) if res.status().is_success() => res.text().await.is_ok_and(|s| s == "verge-e2e"),
            _ => false,
        }
    };
    let before = core.snapshot().await?;
    assert!(!fetch().await, "taking a snapshot must not change traffic");
    let rules = vec![format!("DST-PORT,{port},DIRECT")];
    let applied = core.apply_rules(&before.profile_id, &before.revision, &rules).await?;
    assert!(fetch().await, "real proxy traffic did not follow new rule");
    assert!(
        core.apply_rules(&before.profile_id, &before.revision, &rules)
            .await
            .is_err()
    );
    assert!(
        core.apply_rules(
            &before.profile_id,
            &applied.revision,
            &[format!("DST-PORT,{port},REJECT")]
        )
        .await
        .is_err()
    );
    assert!(fetch().await, "a conflicting draft changed live behavior");
    drop(core);
    // Let the killed child release its fixed controller and proxy ports.
    sleep(Duration::from_millis(250)).await;
    let core = ConfigService::start(options()).await?;
    assert_eq!(core.snapshot().await?.revision, applied.revision);
    assert!(fetch().await, "persisted upstream overlay wasn't restored");
    core.rollback(&before.profile_id, &applied.revision, &applied.rollback_id)
        .await?;
    assert!(!fetch().await, "undo did not restore baseline route");
    origin_task.abort();
    Ok(())
}
