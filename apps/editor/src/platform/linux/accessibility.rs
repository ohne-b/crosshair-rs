use anyhow::Result;
use std::sync::Arc;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedValue,
};

#[derive(Clone)]
pub struct Appearance {
    pub text_scale: f32,
    pub animations: bool,
    pub colors: Option<[u32; 4]>,
}

fn read(portal: &Proxy<'_>) -> Appearance {
    let get = |namespace: &str, key: &str| {
        portal
            .call::<_, _, OwnedValue>("ReadOne", &(namespace, key))
            .ok()
    };
    let desktop = "org.gnome.desktop.interface";
    let high_contrast = get("org.freedesktop.appearance", "contrast")
        .and_then(|v| u32::try_from(v).ok())
        == Some(1);
    Appearance {
        text_scale: get(desktop, "text-scaling-factor")
            .and_then(|v| f64::try_from(v).ok())
            .filter(|v| v.is_finite())
            .unwrap_or(1.0)
            .clamp(1.0, 2.25) as f32,
        animations: get(desktop, "enable-animations")
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(true),
        colors: high_contrast.then_some([0, 0xffffff, 0x00ffff, 0]),
    }
}

pub struct Watcher {
    _worker: std::thread::JoinHandle<()>,
}

impl Watcher {
    pub fn new(changed: Arc<dyn Fn(Appearance) + Send + Sync>) -> Result<Self> {
        // A missing portal must not prevent startup. The Slint defaults and
        // native monitor scaling remain available without a session bus.
        Ok(Self {
            _worker: std::thread::Builder::new()
                .name("appearance".into())
                .spawn(move || {
                    let Ok(bus) = Connection::session() else {
                        return;
                    };
                    let Ok(portal) = Proxy::new(
                        &bus,
                        "org.freedesktop.portal.Desktop",
                        "/org/freedesktop/portal/desktop",
                        "org.freedesktop.portal.Settings",
                    ) else {
                        return;
                    };
                    let Ok(signals) = portal.receive_signal("SettingChanged") else {
                        return;
                    };
                    changed(read(&portal));
                    for signal in signals {
                        if let Ok((namespace, key, _)) =
                            signal.body().deserialize::<(String, String, OwnedValue)>()
                            && matches!(
                                (namespace.as_str(), key.as_str()),
                                ("org.freedesktop.appearance", "contrast")
                                    | (
                                        "org.gnome.desktop.interface",
                                        "text-scaling-factor" | "enable-animations"
                                    )
                            )
                        {
                            changed(read(&portal));
                        }
                    }
                })?,
        })
    }
}
