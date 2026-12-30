//! Win32 and AppKit both require creation on the GUI event loop thread.
use super::{Action, ITEMS};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};

pub struct Tray(Option<TrayIcon>);

impl Tray {
    pub fn start() -> Self {
        Self(build().ok())
    }

    pub fn available(&self) -> bool {
        self.0.is_some()
    }

    pub fn poll(&self) -> Option<Action> {
        let event = MenuEvent::receiver().try_recv().ok()?;
        ITEMS
            .iter()
            .find(|(_, label)| event.id.as_ref() == *label)
            .map(|&(action, _)| action)
    }
}

fn build() -> anyhow::Result<TrayIcon> {
    let menu = Menu::new();
    for (_, label) in ITEMS {
        menu.append(&MenuItem::with_id(label, label, true, None))?;
    }
    Ok(TrayIconBuilder::new()
        .with_tooltip("Looseleaf")
        .with_icon(Icon::from_rgba(super::icon()?, 32, 32)?)
        .with_menu(Box::new(menu))
        .build()?)
}
