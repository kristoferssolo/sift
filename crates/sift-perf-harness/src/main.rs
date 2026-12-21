//! CLI entrypoint for `sift-perf-harness`

use std::{env, path::PathBuf, process::ExitCode};

use sift_perf_harness::{error::HarnessError, format_report_text, run_harness};

struct CliArgs {
    binary: PathBuf,
    settle_secs: u64,
    idle_secs: u64,
    frames: usize,
    json: bool,
    show_help: bool,
}

impl Default for CliArgs {
    fn default() -> Self {
        Self {
            binary: PathBuf::from("target/release/sift"),
            settle_secs: 3,
            idle_secs: 10,
            frames: 120,
            json: false,
            show_help: false,
        }
    }
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<CliArgs, HarnessError> {
    let mut parsed = CliArgs::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                parsed.show_help = true;
                return Ok(parsed);
            }
            "--bin" => {
                let value = iter.next().ok_or_else(|| {
                    HarnessError::InvalidArgs("`--bin` requires a path argument".to_owned())
                })?;
                parsed.binary = PathBuf::from(value);
            }
            "--settle-secs" => {
                let value = iter.next().ok_or_else(|| {
                    HarnessError::InvalidArgs("`--settle-secs` requires an integer".to_owned())
                })?;
                parsed.settle_secs = value.parse().map_err(|err| {
                    HarnessError::InvalidArgs(format!("invalid `--settle-secs` `{value}`: {err}"))
                })?;
            }
            "--idle-secs" => {
                let value = iter.next().ok_or_else(|| {
                    HarnessError::InvalidArgs("`--idle-secs` requires an integer".to_owned())
                })?;
                parsed.idle_secs = value.parse().map_err(|err| {
                    HarnessError::InvalidArgs(format!("invalid `--idle-secs` `{value}`: {err}"))
                })?;
                if parsed.idle_secs == 0 {
                    return Err(HarnessError::InvalidArgs(
                        "`--idle-secs` must be greater than zero".to_owned(),
                    ));
                }
            }
            "--frames" => {
                let value = iter.next().ok_or_else(|| {
                    HarnessError::InvalidArgs("`--frames` requires an integer".to_owned())
                })?;
                parsed.frames = value.parse().map_err(|err| {
                    HarnessError::InvalidArgs(format!("invalid `--frames` `{value}`: {err}"))
                })?;
                if parsed.frames == 0 {
                    return Err(HarnessError::InvalidArgs(
                        "`--frames` must be greater than zero".to_owned(),
                    ));
                }
            }
            "--json" => {
                parsed.json = true;
            }
            other => {
                return Err(HarnessError::InvalidArgs(format!(
                    "unrecognized argument `{other}` (pass `--help` for usage)"
                )));
            }
        }
    }
    Ok(parsed)
}

fn print_help() {
    println!(
        "\
Usage: sift-perf-harness [OPTIONS]

Launch the compiled `sift` binary and measure idle CPU, wakeups, RSS and frame times.

Options:
  --bin <PATH>           Path to the `sift` executable [default: target/release/sift]
  --settle-secs <SECS>   Seconds to wait before opening the idle window [default: 3]
  --idle-secs <SECS>     Duration of the static idle measurement window [default: 10]
  --frames <COUNT>       Inter-frame intervals to collect in the frames probe [default: 120]
  --json                 Emit JSON instead of the Markdown summary
  -h, --help             Print this help message"
    );
}

fn run() -> Result<(), HarnessError> {
    let args = parse_args(env::args().skip(1))?;
    if args.show_help {
        print_help();
        return Ok(());
    }
    let report = run_harness(&args.binary, args.settle_secs, args.idle_secs, args.frames)?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print!("{}", format_report_text(&report));
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_custom_flags() {
        let args = parse_args(
            [
                "--bin",
                "/tmp/sift",
                "--settle-secs",
                "2",
                "--idle-secs",
                "30",
                "--frames",
                "60",
                "--json",
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .unwrap();
        assert_eq!(args.binary, PathBuf::from("/tmp/sift"));
        assert_eq!(args.settle_secs, 2);
        assert_eq!(args.idle_secs, 30);
        assert_eq!(args.frames, 60);
        assert!(args.json);
    }

    #[test]
    fn rejects_zero_idle_secs_and_unknown_flags() {
        assert!(parse_args(["--idle-secs".to_owned(), "0".to_owned()]).is_err());
        assert!(parse_args(["--bogus".to_owned()]).is_err());
    }
}
