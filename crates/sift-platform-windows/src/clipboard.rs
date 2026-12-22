//! Who set the clipboard, from the owning window's process
use sift_platform_api::ClipboardOwner;

/// Classifies the clipboard owner by process id
///
/// `owner` is the process of the clipboard owner window, `None` when no
/// window owns the clipboard (a client opened it without a window). `game`
/// is the tracked game's process.
#[must_use]
pub fn owner_of(owner: Option<u32>, own: u32, game: Option<u32>) -> ClipboardOwner {
    match owner {
        None => ClipboardOwner::Unknown,
        Some(process) if process == own => ClipboardOwner::Sift,
        Some(process) if Some(process) == game => ClipboardOwner::Game,
        Some(_) => ClipboardOwner::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_are_told_apart_by_process() {
        assert_eq!(owner_of(None, 1, Some(2)), ClipboardOwner::Unknown);
        assert_eq!(owner_of(Some(1), 1, Some(2)), ClipboardOwner::Sift);
        assert_eq!(owner_of(Some(2), 1, Some(2)), ClipboardOwner::Game);
        assert_eq!(owner_of(Some(3), 1, Some(2)), ClipboardOwner::Other);
        assert_eq!(owner_of(Some(2), 1, None), ClipboardOwner::Other);
    }
}
