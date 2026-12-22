//! Opens web pages in the user's browser

use std::{
    io::{Error, ErrorKind, Result},
    process::{Command, Stdio},
    thread,
};

/// Open `url` in the default browser, without waiting for it
///
/// # Errors
///
/// Returns an [`ErrorKind::InvalidInput`] error for anything but an
/// `https://` address without spaces or quotes, or the error of the
/// platform's opener if it does not start.
pub fn open_link(url: &str) -> Result<()> {
    if !is_web_page(url) {
        return Err(Error::new(ErrorKind::InvalidInput, "not a web page"));
    }
    let mut child = opener()
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Collects the opener's exit, which would otherwise stay a zombie
    thread::Builder::new()
        .name("sift-open-link".to_owned())
        .spawn(move || child.wait())?;
    Ok(())
}

/// The opener takes other addresses as files or programs to run
fn is_web_page(url: &str) -> bool {
    let plain = |c: char| c.is_ascii_graphic() && c != '"';
    url.starts_with("https://") && url.chars().all(plain)
}

/// The command that opens the address appended to it
fn opener() -> Command {
    if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_web_addresses_open() {
        assert!(is_web_page(
            "https://www.pathofexile.com/trade/search/Standard?q=%7B%22a%22%3A1%7D"
        ));
        for url in [
            "",
            "http://example.com",
            "file:///etc/passwd",
            "-a Calculator",
            "https://example.com/\" & calc",
            "https://example.com/a b",
        ] {
            let error = open_link(url).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidInput, "{url}");
        }
    }
}
