//! Best-effort desktop controls. The tray sends the same commands as the app
//! and never grants access. Neither icon nor notification carries user data.
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::Tray;

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod native;
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use native::Tray;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Show,
    Pause,
    Resume,
    Cancel,
}

const ITEMS: [(Action, &str); 4] = [
    (Action::Show, "Show Looseleaf"),
    (Action::Pause, "Pause triggers"),
    (Action::Resume, "Resume triggers"),
    (Action::Cancel, "Cancel job"),
];

fn icon() -> image::ImageResult<Vec<u8>> {
    let image = image::load_from_memory(include_bytes!("../../../../assets/looseleaf.png"))?;
    Ok(image
        .resize_exact(32, 32, image::imageops::FilterType::Lanczos3)
        .into_rgba8()
        .into_raw())
}

/// Never block GPUI or accumulate workers when the desktop service stalls.
pub fn notify(success: bool) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    let message = if success {
        "Workflow finished"
    } else {
        "Workflow needs attention"
    };
    if std::thread::Builder::new()
        .name("looseleaf-notification".into())
        .spawn(move || {
            #[cfg(target_os = "linux")]
            let _ = linux::notify(message);
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            let _ = notify_rust::Notification::new()
                .summary("Looseleaf")
                .body(message)
                .show();
            BUSY.store(false, Ordering::Relaxed);
        })
        .is_err()
    {
        BUSY.store(false, Ordering::Relaxed);
    }
}
