//! Export StatusNotifierItem and its static DBusMenu directly on the session
//! bus. This avoids a second (GTK) event loop alongside GPUI on Wayland/X11.
use super::{Action, ITEMS};
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender},
};
use std::time::Duration;
use zbus::{
    blocking::{connection::Builder, fdo::DBusProxy},
    zvariant::{ObjectPath, Value},
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const TIMEOUT: Duration = Duration::from_secs(3);

pub struct Tray {
    actions: Receiver<Action>,
    available: Arc<AtomicBool>,
    _lifetime: mpsc::Sender<()>,
}

impl Tray {
    pub fn start() -> Self {
        let (send, actions) = mpsc::sync_channel(8);
        let (lifetime, stop) = mpsc::channel();
        let available = Arc::new(AtomicBool::new(false));
        let status = available.clone();
        let _ = std::thread::Builder::new()
            .name("looseleaf-tray".into())
            .spawn(move || {
                let _ = serve(send, &status, stop);
                status.store(false, Ordering::Relaxed);
            });
        Self {
            actions,
            available,
            _lifetime: lifetime,
        }
    }

    pub fn poll(&self) -> Option<Action> {
        self.actions.try_recv().ok()
    }

    pub fn available(&self) -> bool {
        self.available.load(Ordering::Relaxed)
    }
}

fn serve(send: SyncSender<Action>, status: &AtomicBool, stop: Receiver<()>) -> zbus::Result<()> {
    let conn = Builder::session()?
        .method_timeout(TIMEOUT)
        .serve_at(ITEM, Item(send.clone()))?
        .serve_at(MENU, Menu(send))?
        .build()?;
    let bus = DBusProxy::new(&conn)?;
    let mut registered = None;
    loop {
        // Re-register when the desktop panel starts late or is replaced.
        let owner = bus.get_name_owner(WATCHER.try_into()?).ok();
        if registered != owner {
            registered = owner.filter(|_| {
                conn.call_method(
                    Some(WATCHER),
                    "/StatusNotifierWatcher",
                    Some(WATCHER),
                    "RegisterStatusNotifierItem",
                    &(ITEM,),
                )
                .is_ok()
            });
            status.store(registered.is_some(), Ordering::Relaxed);
        }
        if !matches!(
            stop.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            return Ok(());
        }
    }
}

pub(super) fn notify(message: &str) -> zbus::Result<()> {
    Builder::session()?
        .method_timeout(TIMEOUT)
        .build()?
        .call_method(
            Some(NOTIFICATIONS),
            "/org/freedesktop/Notifications",
            Some(NOTIFICATIONS),
            "Notify",
            &(
                "Looseleaf",
                0u32,
                "looseleaf",
                "Looseleaf",
                message,
                Vec::<String>::new(),
                Properties::new(),
                5000i32,
            ),
        )?;
    Ok(())
}

struct Item(SyncSender<Action>);

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "looseleaf"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "Looseleaf"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> u32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        "looseleaf"
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        let Ok(mut rgba) = super::icon() else {
            return Vec::new();
        };
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.rotate_right(1); // network byte order ARGB32
        }
        vec![(32, 32, rgba)]
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU)
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        true
    }

    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.0.try_send(Action::Show);
    }
}

type Properties = HashMap<String, Value<'static>>;
type Layout = (i32, Properties, Vec<Value<'static>>);

fn item(id: i32) -> Option<&'static (Action, &'static str)> {
    ITEMS.get(usize::try_from(id).ok()?.checked_sub(1)?)
}

fn properties(id: i32) -> Properties {
    if id == 0 {
        return HashMap::from([("children-display".into(), Value::from("submenu"))]);
    }
    let Some((_, label)) = item(id) else {
        return Properties::new();
    };
    HashMap::from([("label".into(), Value::from(*label))])
}

struct Menu(SyncSender<Action>);

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    fn get_layout(&self, parent: i32, depth: i32, _names: Vec<String>) -> (u32, Layout) {
        let children = if parent == 0 && depth != 0 {
            (1..=ITEMS.len() as i32)
                .map(|id| Value::from((id, properties(id), Vec::<Value>::new())))
                .collect()
        } else {
            Vec::new()
        };
        (1, (parent, properties(parent), children))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Properties)> {
        (0..=ITEMS.len() as i32)
            .filter(|id| ids.is_empty() || ids.contains(id))
            .map(|id| (id, properties(id)))
            .collect()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    fn event_group(&self, events: Vec<(i32, String, Value<'_>, u32)>) -> Vec<i32> {
        for (id, event, data, time) in events {
            self.event(id, &event, data, time);
        }
        Vec::new()
    }

    fn event(&self, id: i32, event: &str, _data: Value<'_>, _time: u32) {
        if event == "clicked"
            && let Some(&(action, _)) = item(id)
        {
            let _ = self.0.try_send(action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_accepts_known_clicks_only() {
        let (send, actions) = mpsc::sync_channel(1);
        let menu = Menu(send.clone());
        let (_, (_, _, children)) = menu.get_layout(0, -1, Vec::new());
        assert_eq!(children.len(), ITEMS.len());
        for id in [i32::MIN, -1, 0, i32::MAX] {
            menu.event(id, "clicked", Value::from(0), 0);
        }
        menu.event(3, "hovered", Value::from(0), 0);
        assert!(actions.try_recv().is_err());
        for (index, (action, label)) in ITEMS.iter().enumerate() {
            let id = index as i32 + 1;
            assert_eq!(properties(id)["label"], Value::from(*label));
            menu.event_group(vec![(id, "clicked".into(), Value::from(0), 0)]);
            assert_eq!(actions.try_recv().unwrap(), *action);
        }
        let item = Item(send);
        assert_eq!(item.icon_pixmap()[0].2.len(), 32 * 32 * 4);
        item.activate(0, 0);
        assert_eq!(actions.try_recv().unwrap(), Action::Show);
    }

    struct Watcher(SyncSender<String>);
    #[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
    impl Watcher {
        fn register_status_notifier_item(
            &self,
            path: &str,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) {
            if path == ITEM
                && let Some(name) = header.sender()
            {
                let _ = self.0.try_send(name.to_string());
            }
        }
    }

    struct Desktop(SyncSender<String>);
    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl Desktop {
        #[allow(clippy::too_many_arguments)] // Fixed protocol signature.
        fn notify(
            &self,
            _app: &str,
            _replace: u32,
            _icon: &str,
            _title: &str,
            body: &str,
            _buttons: Vec<String>,
            _hints: HashMap<String, Value<'_>>,
            _timeout: i32,
        ) -> u32 {
            let _ = self.0.try_send(body.to_string());
            1
        }
    }

    #[test]
    #[ignore = "requires dbus-run-session for a private test desktop"]
    fn private_tray_session() -> anyhow::Result<()> {
        const CHILD: &str = "LOOSELEAF_TRAY_PRIVATE_SESSION";
        if std::env::var_os(CHILD).is_none() {
            let temp = tempfile::tempdir()?;
            let config = temp.path().join("session.conf");
            std::fs::write(
                &config,
                r#"<busconfig>
                <type>session</type><listen>unix:tmpdir=/tmp</listen>
                <policy context="default">
                    <allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/>
                </policy>
            </busconfig>"#,
            )?;
            let output = std::process::Command::new("dbus-run-session")
                .arg("--config-file")
                .arg(config)
                .arg("--")
                .arg(std::env::current_exe()?)
                .args(["--ignored", "private_tray_session", "--nocapture"])
                .env(CHILD, "1")
                .output()?;
            assert!(output.status.success(), "{output:?}");
            return Ok(());
        }
        let (items, registered) = mpsc::sync_channel(1);
        let (messages, alerts) = mpsc::sync_channel(1);
        let desktop = Builder::session()?
            .method_timeout(TIMEOUT)
            .name(WATCHER)?
            .name(NOTIFICATIONS)?
            .serve_at("/StatusNotifierWatcher", Watcher(items))?
            .serve_at("/org/freedesktop/Notifications", Desktop(messages))?
            .build()?;
        let tray = Tray::start();
        let name = registered.recv_timeout(TIMEOUT)?;
        let menu =
            zbus::blocking::Proxy::new(&desktop, name.as_str(), MENU, "com.canonical.dbusmenu")?;
        let layout = menu.call_method("GetLayout", &(0i32, -1i32, Vec::<String>::new()))?;
        assert_eq!(layout.body().signature(), "u(ia{sv}av)");
        menu.call::<_, _, ()>("Event", &(2i32, "clicked", Value::from(0), 0u32))?;
        assert_eq!(tray.poll(), Some(Action::Pause));
        assert!(tray.available());
        super::super::notify(false);
        assert_eq!(alerts.recv_timeout(TIMEOUT)?, "Workflow needs attention");
        Ok(())
    }
}
