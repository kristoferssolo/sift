//! The extended window styles an overlay keeps whatever winit writes
//!
//! winit rewrites `GWL_EXSTYLE` wholesale whenever one of its window flags
//! changes, so a style set once is lost on the next change. The overlay
//! subclass passes every proposed style through [`enforce`] on
//! `WM_STYLECHANGING`.

/// `WS_EX_TOPMOST`
pub const TOPMOST: u32 = 0x0000_0008;
/// `WS_EX_TRANSPARENT`: hit testing skips the window
pub const TRANSPARENT: u32 = 0x0000_0020;
/// `WS_EX_TOOLWINDOW`: no taskbar button and no Alt+Tab entry
pub const TOOL_WINDOW: u32 = 0x0000_0080;
/// `WS_EX_APPWINDOW`: forces a taskbar button
pub const APP_WINDOW: u32 = 0x0004_0000;
/// `WS_EX_LAYERED`
pub const LAYERED: u32 = 0x0008_0000;
/// `WS_EX_NOACTIVATE`: clicks and showing never take the foreground
pub const NO_ACTIVATE: u32 = 0x0800_0000;

/// Styles every overlay window carries
pub const REQUIRED: u32 = TOPMOST | TOOL_WINDOW | NO_ACTIVATE;

/// Styles that make the whole window pass clicks through
pub const PASS_THROUGH: u32 = TRANSPARENT | LAYERED;

/// The style an overlay window keeps when `proposed` is written
///
/// `pass_through` is set for passive and hidden surfaces, whose every click
/// reaches the window below.
#[must_use]
pub const fn enforce(proposed: u32, pass_through: bool) -> u32 {
    let style = (proposed | REQUIRED) & !APP_WINDOW;
    if pass_through {
        style | PASS_THROUGH
    } else {
        style & !PASS_THROUGH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_styles_survive_a_wholesale_rewrite() {
        let winit = APP_WINDOW | 0x0000_0100;
        let kept = enforce(winit, false);
        assert_eq!(kept & REQUIRED, REQUIRED);
        assert_eq!(kept & APP_WINDOW, 0);
        assert_eq!(kept & 0x0000_0100, 0x0000_0100);
    }

    #[test]
    fn pass_through_is_set_or_cleared_as_a_pair() {
        assert_eq!(enforce(0, true) & PASS_THROUGH, PASS_THROUGH);
        assert_eq!(enforce(TRANSPARENT | LAYERED, false) & PASS_THROUGH, 0);
    }
}
