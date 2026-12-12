//! Bound launcher dispatch without terminating the Agent it successfully opens.
use std::{
    io,
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

pub(crate) fn status(command: &mut Command) -> io::Result<ExitStatus> {
    bounded_status(command, Duration::from_secs(15))
}

fn bounded_status(command: &mut Command, timeout: Duration) -> io::Result<ExitStatus> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match result {
                    Err(error) => error,
                    _ => io::Error::new(io::ErrorKind::TimedOut, "Terminal launcher did not acknowledge the request; check system automation permissions and retry"),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_launcher_child() {
        if std::env::var_os("VARY_TEST_LAUNCHER_HANG").is_some() {
            std::thread::sleep(Duration::from_secs(30));
        }
    }

    #[test]
    fn hung_launcher_is_reaped_and_successful_dispatch_is_preserved() {
        let binary = std::env::current_exe().unwrap();
        let args = [
            "--exact",
            "session_manager::terminal::dispatch::tests::synthetic_launcher_child",
        ];
        let started = Instant::now();
        let error = bounded_status(
            Command::new(&binary)
                .args(args)
                .env("VARY_TEST_LAUNCHER_HANG", "1"),
            Duration::from_millis(100),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(
            bounded_status(Command::new(binary).args(args), Duration::from_secs(3))
                .unwrap()
                .success()
        );
    }
}
