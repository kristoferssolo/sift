//! Operating system and desktop session details for the bundle

use std::{collections::BTreeMap, env, fs};

use serde::Serialize;

/// Session variables that identify the display server and desktop
const SESSION_VARS: &[&str] = &[
    "XDG_SESSION_TYPE",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "DESKTOP_SESSION",
    "WAYLAND_DISPLAY",
    "DISPLAY",
];

/// What the process knows about the machine without spawning commands
#[derive(Clone, Debug, Serialize)]
pub struct SystemInfo {
    pub os: &'static str,
    pub family: &'static str,
    pub arch: &'static str,
    /// `PRETTY_NAME` from `/etc/os-release` on Linux
    pub distribution: Option<String>,
    /// Kernel release on Linux
    pub kernel: Option<String>,
    /// Display and desktop session variables that are set
    pub session: BTreeMap<&'static str, String>,
}

impl SystemInfo {
    #[must_use]
    pub fn collect() -> Self {
        Self {
            os: env::consts::OS,
            family: env::consts::FAMILY,
            arch: env::consts::ARCH,
            distribution: fs::read_to_string("/etc/os-release")
                .ok()
                .and_then(|release| pretty_name(&release)),
            kernel: fs::read_to_string("/proc/sys/kernel/osrelease")
                .ok()
                .map(|release| release.trim().to_owned()),
            session: SESSION_VARS
                .iter()
                .filter_map(|&key| env::var(key).ok().map(|value| (key, value)))
                .collect(),
        }
    }
}

fn pretty_name(os_release: &str) -> Option<String> {
    os_release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map(|value| value.trim().trim_matches(['"', '\'']).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_name_is_unquoted() {
        let release = "NAME=\"Debian GNU/Linux\"\nPRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\n";
        assert_eq!(
            pretty_name(release).as_deref(),
            Some("Debian GNU/Linux 13 (trixie)")
        );
        assert_eq!(pretty_name("NAME=x"), None);
    }
}
