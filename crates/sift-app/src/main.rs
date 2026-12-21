//! Layer 6 composition root for the native overlay for Path of Exile and Path of Exile 2

pub mod diagnose;

use std::{future::Future, path::PathBuf, time::Duration};

#[cfg(feature = "perf-probe")]
use clap::ValueEnum;
use clap::{Parser, Subcommand};
use color_eyre::eyre::{Result, eyre};
use sift_core::CoreHandle;
use sift_diag::Config;
use sift_game::Game;
use sift_shell::{Shell, ShellKind};
#[cfg(feature = "perf-probe")]
use sift_shell_winit::PerfProbe;
use sift_shell_winit::RegularWindow;
use sift_store::AppDirs;
use tokio::{
    runtime::{Builder, Handle, Runtime},
    sync::watch,
};

const RUNTIME_WORKER_THREADS: usize = 2;
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

#[cfg(feature = "perf-probe")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum PerfProbeMode {
    Idle,
    Frames,
}

/// Native overlay for Path of Exile and Path of Exile 2
#[derive(Debug, Parser)]
#[command(name = "sift", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Start without opening an initial window
    #[arg(long)]
    daemon: bool,

    /// Internal performance telemetry probe mode used by `sift-perf-harness`
    #[cfg(feature = "perf-probe")]
    #[arg(long, hide = true)]
    perf_probe: Option<PerfProbeMode>,

    /// Number of inter-frame intervals to record when `--perf-probe frames` is set
    #[cfg(feature = "perf-probe")]
    #[arg(long, hide = true, default_value_t = 120)]
    perf_frames: usize,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Write a redacted diagnostics bundle for bug reports and live gate evidence
    Diagnose {
        /// Bundle path [default: sift-diagnose-UNIXTIME.json in the current directory]
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
}

enum AppShell {
    Regular(RegularWindow),
    #[cfg(feature = "perf-probe")]
    Probed(RegularWindow, PerfProbe),
}

impl Shell for AppShell {
    type Error = <RegularWindow as Shell>::Error;

    fn run(self) -> std::result::Result<(), Self::Error> {
        match self {
            Self::Regular(window) => window.run(),
            #[cfg(feature = "perf-probe")]
            Self::Probed(window, probe) => window.run_with_perf_probe(probe),
        }
    }
}

fn build_runtime() -> Result<Runtime> {
    Builder::new_multi_thread()
        .worker_threads(RUNTIME_WORKER_THREADS)
        .thread_name("sift-rt")
        .enable_all()
        .build()
        .map_err(Into::into)
}

fn run_with_shell<S, F, Sig>(build_shell: F, shutdown_signal: Sig) -> Result<()>
where
    S: Shell,
    S::Error: std::error::Error + Send + Sync + 'static,
    F: FnOnce(CoreHandle, Handle, watch::Receiver<bool>) -> S,
    Sig: Future<Output = ()> + Send + 'static,
{
    let runtime = build_runtime()?;
    let (core_handle, core_channels) = sift_core::channels(Game::Poe1);
    let core_task = runtime.spawn(sift_core::run(core_channels));

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let signal_task = runtime.spawn(async move {
        shutdown_signal.await;
        let _ = shutdown_tx.send(true);
    });

    let shell = build_shell(core_handle, runtime.handle().clone(), shutdown_rx);
    let shell_result = shell.run();

    signal_task.abort();
    let shutdown_result =
        runtime.block_on(async { tokio::time::timeout(SHUTDOWN_TIMEOUT, core_task).await });
    runtime.shutdown_timeout(SHUTDOWN_TIMEOUT);

    shell_result?;
    match shutdown_result {
        Ok(Ok(())) => Ok(()),
        Ok(Err(join_err)) => Err(join_err.into()),
        Err(_elapsed) => Err(eyre!(
            "sift-core task did not exit within {SHUTDOWN_TIMEOUT:?}"
        )),
    }
}

const fn build_app_shell(
    cli: &Cli,
    core_handle: CoreHandle,
    runtime_handle: Handle,
    shutdown_rx: watch::Receiver<bool>,
) -> AppShell {
    match sift_shell::select() {
        ShellKind::RegularWindow => {
            let window = if cli.daemon {
                RegularWindow::daemon(core_handle, runtime_handle, shutdown_rx)
            } else {
                RegularWindow::new(core_handle, runtime_handle, shutdown_rx)
            };
            #[cfg(feature = "perf-probe")]
            if let Some(mode) = cli.perf_probe {
                let probe = match mode {
                    PerfProbeMode::Idle => PerfProbe::Idle,
                    PerfProbeMode::Frames => PerfProbe::Frames {
                        sample_frames: cli.perf_frames,
                    },
                };
                return AppShell::Probed(window, probe);
            }
            AppShell::Regular(window)
        }
    }
}

fn main() -> Result<()> {
    color_eyre::install()?;
    let cli = Cli::parse();
    let dirs = AppDirs::discover();

    if let Some(Command::Diagnose { output }) = &cli.command {
        let path = diagnose::run(dirs.as_ref(), output.as_deref())?;
        println!("{}", path.display());
        return Ok(());
    }

    let _diagnostics = sift_diag::install(Config::new(
        dirs.map(|dirs| dirs.logs),
        env!("CARGO_PKG_VERSION"),
    ))?;
    run_with_shell(
        |core_handle, runtime_handle, shutdown_rx| {
            build_app_shell(&cli, core_handle, runtime_handle, shutdown_rx)
        },
        async {
            let _ = tokio::signal::ctrl_c().await;
        },
    )
}

#[cfg(test)]
mod tests {
    use std::{convert::Infallible, future::pending, io, sync::mpsc};

    use clap::CommandFactory;
    use sift_core::{AppSnapshot, Command};
    use tokio::sync::oneshot;

    use super::*;

    struct WindowCloseShell {
        core: CoreHandle,
        runtime: Handle,
        shutdown: watch::Receiver<bool>,
        observed: mpsc::Sender<(AppSnapshot, bool)>,
    }

    impl Shell for WindowCloseShell {
        type Error = Infallible;

        fn run(mut self) -> std::result::Result<(), Self::Error> {
            let outcome = self.runtime.block_on(async {
                let _ = self
                    .core
                    .commands
                    .send(Command::SelectGame(Game::Poe2))
                    .await;
                let _ = self.core.snapshot.changed().await;
                (*self.core.snapshot.borrow(), *self.shutdown.borrow())
            });
            let _ = self.observed.send(outcome);
            Ok(())
        }
    }

    struct WaitForShutdownShell {
        _core: CoreHandle,
        runtime: Handle,
        shutdown: watch::Receiver<bool>,
        observed_shutdown: mpsc::Sender<bool>,
    }

    impl Shell for WaitForShutdownShell {
        type Error = Infallible;

        fn run(mut self) -> std::result::Result<(), Self::Error> {
            let saw_shutdown = self.runtime.block_on(async {
                tokio::time::timeout(
                    Duration::from_secs(1),
                    self.shutdown.wait_for(|&shutdown| shutdown),
                )
                .await
                .is_ok_and(|res| res.is_ok())
            });
            let _ = self.observed_shutdown.send(saw_shutdown);
            Ok(())
        }
    }

    struct FailingShell {
        _core: CoreHandle,
    }

    impl Shell for FailingShell {
        type Error = io::Error;

        fn run(self) -> std::result::Result<(), Self::Error> {
            Err(io::Error::other("simulated shell failure"))
        }
    }

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn window_close_shuts_down_core_and_shared_runtime_cleanly() {
        let (tx, rx) = mpsc::channel();
        let result = run_with_shell(
            |core, runtime, shutdown| WindowCloseShell {
                core,
                runtime,
                shutdown,
                observed: tx,
            },
            pending(),
        );
        assert!(result.is_ok());
        assert_eq!(rx.recv(), Ok((AppSnapshot { game: Game::Poe2 }, false)));
    }

    #[test]
    fn ctrl_c_signal_wakes_shell_and_shuts_down_cleanly() {
        let (trigger_tx, trigger_rx) = oneshot::channel::<()>();
        let (observed_tx, observed_rx) = mpsc::channel();

        let result = run_with_shell(
            |core, runtime, shutdown| {
                let _ = trigger_tx.send(());
                WaitForShutdownShell {
                    _core: core,
                    runtime,
                    shutdown,
                    observed_shutdown: observed_tx,
                }
            },
            async move {
                let _ = trigger_rx.await;
            },
        );
        assert!(result.is_ok());
        assert_eq!(observed_rx.recv(), Ok(true));
    }

    #[test]
    fn shell_error_still_shuts_down_core_and_runtime_cleanly() {
        let result = run_with_shell(
            |core, _runtime, _shutdown| FailingShell { _core: core },
            pending(),
        );
        assert!(result.is_err());
    }
}
