//! End-to-end process shutdown tests for the `sift` binary

#[cfg(unix)]
mod unix_shutdown {
    use std::{
        io,
        process::{Child, Command, ExitStatus, Stdio},
        thread,
        time::{Duration, Instant},
    };

    const STARTUP_WAIT: Duration = Duration::from_millis(1200);
    const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

    fn spawn_sift(args: &[&str]) -> io::Result<Child> {
        Command::new(env!("CARGO_BIN_EXE_sift"))
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
    }

    fn send_sigint(pid: u32) -> io::Result<ExitStatus> {
        Command::new("kill")
            .args(["-INT", &pid.to_string()])
            .status()
    }

    fn wait_for_exit(child: &mut Child, timeout: Duration) -> io::Result<Option<ExitStatus>> {
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(Some(status));
            }
            if start.elapsed() >= timeout {
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "requires an active desktop GUI session"]
    fn daemon_exits_cleanly_on_sigint() {
        let mut child = spawn_sift(&["--daemon"]).expect("spawn sift daemon");
        thread::sleep(STARTUP_WAIT);
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "daemon exited before SIGINT"
        );

        let kill_status = send_sigint(child.id()).expect("send SIGINT");
        assert!(kill_status.success(), "kill -INT failed: {kill_status}");

        let status = wait_for_exit(&mut child, SHUTDOWN_TIMEOUT)
            .expect("wait for daemon exit")
            .expect("daemon did not exit within timeout");
        assert!(status.success(), "expected exit 0 on SIGINT, got {status}");
    }

    #[test]
    #[ignore = "requires an active desktop GUI session"]
    fn regular_window_exits_cleanly_on_sigint() {
        let mut child = spawn_sift(&[]).expect("spawn sift window");
        thread::sleep(STARTUP_WAIT);
        assert!(
            child.try_wait().expect("poll child").is_none(),
            "window exited before SIGINT"
        );

        let kill_status = send_sigint(child.id()).expect("send SIGINT");
        assert!(kill_status.success(), "kill -INT failed: {kill_status}");

        let status = wait_for_exit(&mut child, SHUTDOWN_TIMEOUT)
            .expect("wait for window exit")
            .expect("window did not exit within timeout");
        assert!(status.success(), "expected exit 0 on SIGINT, got {status}");
    }
}
