//! Layer 6 decorated development window on iced and winit
use sift_core::AppSnapshot;
use sift_shell::Shell;

pub struct RegularWindow(pub AppSnapshot);
impl Shell for RegularWindow {
    type Error = iced::Error;
    fn run(self) -> iced::Result {
        iced::application(move || self.0, |_: &mut AppSnapshot, ()| {}, sift_ui::view)
            .title("Sift")
            .theme(iced::Theme::Dark)
            .run()
    }
}
