use super::*;

#[test]
fn active_days_survive_restart_and_count_distinct_dates() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("star-usage.json");
    let first = UsageDays::new(path.clone());
    first.record("2026-12-01".parse()?);
    first.record("2026-12-01".parse()?);
    first.record("2026-12-02".parse()?);
    assert!(!first.eligible());
    let restarted = UsageDays::new(path.clone());
    assert!(!restarted.eligible());
    restarted.record("2026-12-04".parse()?);
    assert!(restarted.eligible());
    assert!(UsageDays::new(path).eligible());
    Ok(())
}

#[test]
fn invalid_local_usage_state_does_not_count() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("star-usage.json");
    std::fs::write(&path, b"[123,true,null]")?;
    assert!(!UsageDays::new(path).eligible());
    Ok(())
}

#[test]
fn invocation_is_fixed_to_the_public_repository() {
    let command = star_command(Path::new("synthetic-gh"));
    let command = command.as_std();
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [
            "api",
            "--hostname",
            "github.com",
            "-X",
            "PUT",
            "user/starred/varium-ai/varyai"
        ]
    );
    assert!(command
        .get_envs()
        .any(|(name, value)| name == "GH_PROMPT_DISABLED"
            && value == Some(std::ffi::OsStr::new("1"))));
}

#[tokio::test]
async fn command_failure_and_timeout_are_recoverable() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    assert!(
        !run(
            star_command(&directory.path().join("missing-gh")),
            Duration::from_secs(1)
        )
        .await
    );
    #[cfg(unix)]
    let command = |exit: &str| {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", exit]).kill_on_drop(true);
        command
    };
    #[cfg(windows)]
    let command = |exit: &str| {
        let mut command = Command::new("cmd.exe");
        command.args(["/D", "/C", exit]).kill_on_drop(true);
        command
    };
    #[cfg(any(unix, windows))]
    {
        assert!(run(command("exit 0"), Duration::from_secs(5)).await);
        assert!(!run(command("exit 1"), Duration::from_secs(5)).await);
    }
    #[cfg(unix)]
    assert!(!run(command("exec /bin/sleep 10"), Duration::from_millis(10)).await);
    Ok(())
}
