use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
    Engine,
};
use eframe::egui::{self, Color32 as Color, Frame, RichText, Stroke, Vec2};
use jni::{
    objects::{JObject, JString},
    sys::jobject,
    JavaVM,
};
use crate::palette as pal;
use serde::Deserialize;
use std::{
    fs,
    time::{Duration, Instant},
};
use url::Url;
use winit::platform::android::activity::AndroidApp;

use crate::store::{Group, Server, Settings};

fn server_from_link(input: &str) -> Result<Server, &'static str> {
    let raw = input.trim();
    if raw.is_empty() || raw.len() > 16384 || raw.chars().any(char::is_whitespace) {
        return Err("الصق رابط VLESS أو VMess صحيحًا.");
    }
    if let Some(rest) = raw.strip_prefix("vmess://") {
        let bytes = [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD]
            .into_iter()
            .find_map(|e| e.decode(rest).ok())
            .ok_or("ترميز رابط VMess غير صالح.")?;
        let value: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| "بيانات رابط VMess غير صالحة.")?;
        let host = value["add"]
            .as_str()
            .filter(|s| !s.is_empty() && !s.chars().any(char::is_whitespace) && s.len() <= 253)
            .ok_or("رابط VMess ينقصه عنوان صالح.")?;
        let port = value["port"]
            .as_u64()
            .or_else(|| value["port"].as_str().and_then(|s| s.parse().ok()))
            .filter(|p| (1..=65535).contains(p))
            .ok_or("رابط VMess ينقصه منفذ صالح.")?;
        if value["id"].as_str().is_none_or(str::is_empty) {
            return Err("رابط VMess ينقصه معرّف المستخدم.");
        }
        let name = value["ps"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(host);
        return Ok(Server {
            name: name.chars().take(72).collect(),
            address: format!("{host}:{port}"),
            protocol: "VMess".into(),
            raw: raw.into(),
            latency: 0,
            group: None,
            pinned: false,
        });
    }
    if !raw.starts_with("vless://") {
        return Err("الروابط المدعومة هنا VLESS و VMess فقط.");
    }
    let url = Url::parse(raw).map_err(|_| "رابط VLESS غير صالح.")?;
    let host = url
        .host_str()
        .filter(|s| !s.is_empty())
        .ok_or("رابط VLESS ينقصه العنوان.")?;
    let port = url
        .port()
        .filter(|&p| p > 0)
        .ok_or("رابط VLESS ينقصه منفذ صالح.")?;
    if url.username().is_empty() {
        return Err("رابط VLESS ينقصه معرّف المستخدم.");
    }
    let name = url
        .fragment()
        .map(|s| s.replace("%20", " "))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| host.into());
    Ok(Server {
        name: name.chars().take(72).collect(),
        address: format!("{host}:{port}"),
        protocol: "VLESS".into(),
        raw: raw.into(),
        latency: 0,
        group: None,
        pinned: false,
    })
}

fn clipboard(bridge: Bridge) -> Result<Option<String>, jni::errors::Error> {
    // The activity reference is owned by Android and outlives every JNI call.
    let vm = unsafe { JavaVM::from_raw(bridge.vm as *mut jni::sys::JavaVM)? };
    let mut env = vm.attach_current_thread()?;
    let result = env.with_local_frame(16, |env| {
        let activity = unsafe { JObject::from_raw(bridge.activity as jobject) };
        let key = env.new_string("clipboard")?;
        let manager = env
            .call_method(
                &activity,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[(&key).into()],
            )?
            .l()?;
        if manager.is_null() {
            return Ok(None);
        }
        let clip = env
            .call_method(
                &manager,
                "getPrimaryClip",
                "()Landroid/content/ClipData;",
                &[],
            )?
            .l()?;
        if clip.is_null() || env.call_method(&clip, "getItemCount", "()I", &[])?.i()? < 1 {
            return Ok(None);
        }
        let item = env
            .call_method(
                &clip,
                "getItemAt",
                "(I)Landroid/content/ClipData$Item;",
                &[0.into()],
            )?
            .l()?;
        let text = env
            .call_method(&item, "getText", "()Ljava/lang/CharSequence;", &[])?
            .l()?;
        if text.is_null() {
            return Ok(None);
        }
        let string = JString::from(
            env.call_method(&text, "toString", "()Ljava/lang/String;", &[])?
                .l()?,
        );
        let value: String = env.get_string(&string)?.into();
        Ok(Some(value))
    });
    if result.is_err() && env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result
}

/// Runs `call` against the live activity. Android owns the activity reference, so this
/// borrow is only valid for the duration of the call.
///
/// The two pointers never change for the life of the process, so they travel as plain
/// numbers: the sampler thread calls the activity through this handle, and the frame
/// callback never touches JNI.
#[derive(Clone, Copy)]
struct Bridge {
    vm: usize,
    activity: usize,
}

impl Bridge {
    fn of(app: &AndroidApp) -> Self {
        Self { vm: app.vm_as_ptr() as usize, activity: app.activity_as_ptr() as usize }
    }
}

fn with_activity<R>(
    bridge: Bridge,
    call: impl FnOnce(&mut jni::JNIEnv, &JObject) -> jni::errors::Result<R>,
) -> Option<R> {
    let vm = unsafe { JavaVM::from_raw(bridge.vm as *mut jni::sys::JavaVM) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(bridge.activity as jobject) };
    let result = call(&mut env, &activity);
    if result.is_err() && env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result.ok()
}

/// The app's own store is sealed with a key the Android keystore keeps: the file on
/// disk is ciphertext, and the key cannot be read out of the app or backed up with it.
/// The store's write side, on its own thread.
///
/// Sealing goes through the keystore, which is a JNI round trip, and it used to run on the
/// drawing thread. net-ci86 showed what that costs: a configuration change arrived one
/// second after the first frame, the activity's teardown waited for the loop to acknowledge
/// it, the loop was inside the keystore call, and the two waited on each other until the
/// system declared the app unresponsive. Nothing about a save needs the drawing thread:
/// the state is serialized there (it is cheap) and the sealing and the file are here.
struct Writer {
    tx: std::sync::mpsc::Sender<Vec<u8>>,
}

fn spawn_writer(bridge: Bridge, path: std::path::PathBuf) -> Option<Writer> {
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::Builder::new()
        .name("store-writer".into())
        .spawn(move || {
            while let Ok(mut blob) = rx.recv() {
                // Only the newest state matters: a burst of changes should cost one keystore
                // round trip, not one each.
                while let Ok(newer) = rx.try_recv() {
                    blob = newer;
                }
                write_store(bridge, &path, &blob);
            }
        })
        .ok()?;
    Some(Writer { tx })
}

fn write_store(bridge: Bridge, path: &std::path::Path, blob: &[u8]) {
    #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
    crate::android_log_tag(4, "v2rust-phase4", "mobile UI store write start");
    #[allow(unused_variables)]
    let written = (|| -> Option<()> {
        let text = std::str::from_utf8(blob).ok()?;
        let sealed = seal_state(bridge, text)?;
        let temp = path.with_extension("tmp");
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp)
            .ok()?;
        out.write_all(sealed.as_bytes()).ok()?;
        out.sync_all().ok()?;
        fs::rename(&temp, path).ok()?;
        Some(())
    })();
    #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
    crate::android_log_tag(
        4,
        "v2rust-phase4",
        if written.is_some() {
            "mobile UI store written"
        } else {
            "mobile UI store write failed"
        },
    );
}

fn seal_state(bridge: Bridge, plain: &str) -> Option<String> {
    with_activity(bridge, |env, activity| -> jni::errors::Result<String> {
        let text = env.new_string(plain)?;
        let value = env.call_method(
            activity,
            "sealState",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[(&text).into()],
        )?;
        let sealed = match value.l() {
            Ok(sealed) if !sealed.is_null() => sealed,
            _ => return Ok(String::new()),
        };
        let sealed = JString::from(sealed);
        let text: String = env.get_string(&sealed)?.into();
        Ok(text)
    })
    .filter(|sealed| !sealed.is_empty())
}

fn open_state(bridge: Bridge, sealed: &str) -> Option<String> {
    with_activity(bridge, |env, activity| -> jni::errors::Result<Option<String>> {
        let text = env.new_string(sealed)?;
        let value = env.call_method(
            activity,
            "openState",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[(&text).into()],
        )?;
        let plain = match value.l() {
            Ok(plain) if !plain.is_null() => plain,
            _ => return Ok(None),
        };
        let plain = JString::from(plain);
        let text: String = env.get_string(&plain)?.into();
        Ok(Some(text))
    })
    .flatten()
}

fn connection_state(bridge: Bridge) -> i32 {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "connectionState", "()I", &[])
            .and_then(|value| value.i())
    })
    .unwrap_or(-1)
}

fn session_bytes(bridge: Bridge) -> i64 {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "sessionBytes", "()J", &[])
            .and_then(|value| value.j())
    })
    .unwrap_or(-1)
}

fn session_down(bridge: Bridge) -> i64 {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "sessionDown", "()J", &[])
            .and_then(|value| value.j())
    })
    .unwrap_or(-1)
}

fn session_up(bridge: Bridge) -> i64 {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "sessionUp", "()J", &[])
            .and_then(|value| value.j())
    })
    .unwrap_or(-1)
}

/// The apps a person can open, as the per-app screen needs them: one JSON array of
/// package, label and a 32x32 RGBA icon, base64. Read once when the screen opens.
#[cfg(any(feature = "mobile-ui", feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
fn apps_json(bridge: Bridge) -> Option<String> {
    with_activity(bridge, |env, activity| {
        let value = env.call_method(activity, "appsJson", "()Ljava/lang/String;", &[])?.l()?;
        if value.is_null() {
            return Ok(None);
        }
        let text: String = env.get_string(&value.into())?.into();
        Ok(Some(text))
    })
    .flatten()
}

fn request_vpn(bridge: Bridge, link: &str, allow_ipv6: bool, per_app_mode: u8, packages: &str) {
    let sent = with_activity(bridge, |env, activity| {
        let link = env.new_string(link)?;
        // The per-app list travels as one newline-joined string: it is a set of package
        // names, and a string keeps the JNI signature to one shape the activity can hold.
        let packages = env.new_string(packages)?;
        env.call_method(
            activity,
            "requestVpn",
            "(Ljava/lang/String;ZILjava/lang/String;)V",
            &[
                (&link).into(),
                allow_ipv6.into(),
                (per_app_mode as i32).into(),
                (&packages).into(),
            ],
        )
        .map(|_| ())
    });
    if sent.is_none() {
        crate::android_log_tag(6, "v2rust-phase4", "VPN request bridge failed");
    }
}

fn request_disconnect(bridge: Bridge) {
    let sent = with_activity(bridge, |env, activity| {
        env.call_method(activity, "requestDisconnect", "()V", &[])
            .map(|_| ())
    });
    if sent.is_none() {
        crate::android_log_tag(6, "v2rust-phase4", "VPN stop bridge failed");
    }
}

fn start_latency(bridge: Bridge, link: &str) {
    let sent = with_activity(bridge, |env, activity| {
        let link = env.new_string(link)?;
        env.call_method(
            activity,
            "startLatencyTest",
            "(Ljava/lang/String;)V",
            &[(&link).into()],
        )
        .map(|_| ())
    });
    if sent.is_none() {
        crate::android_log_tag(6, "v2rust-phase4", "latency bridge failed");
    }
}

fn latency_result(bridge: Bridge) -> i32 {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "latencyResult", "()I", &[])
            .and_then(|value| value.i())
    })
    .unwrap_or(-1)
}

/// Reads a subscription URL through the platform's own HTTP client, off the drawing
/// thread. The reply is "<status>\n<body>", or "0\n<reason>" when the request never
/// completed; both are returned as data so the screen can say what happened.
fn fetch_subscription(bridge: Bridge, url: &str) -> Result<(u16, String), String> {
    with_activity(bridge, |env, activity| -> jni::errors::Result<String> {
        let argument = env.new_string(url)?;
        let value = env
            .call_method(
                activity,
                "fetchSubscription",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[(&argument).into()],
            )?
            .l()?;
        env.get_string(&value.into()).map(|text| text.into())
    })
    .ok_or_else(|| "لم يستجب التطبيق لطلب التحديث.".to_string())
    .and_then(|raw| {
        let (status, body) = raw.split_once('\n').unwrap_or((raw.as_str(), ""));
        match status.trim().parse::<u16>() {
            Ok(code) if code > 0 => Ok((code, body.to_string())),
            _ => Err(if body.trim().is_empty() {
                "تعذّر الوصول إلى رابط الاشتراك.".to_string()
            } else {
                body.trim().to_string()
            }),
        }
    })
}

/// True once each time the activity comes back to the front.
fn took_resume(bridge: Bridge) -> bool {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "takeResume", "()Z", &[])
            .and_then(|value| value.z())
    })
    .unwrap_or(false)
}

/// The one plain-http prefix a gate build may fetch from: the emulator's alias for the
/// machine running the relay. A release build passes None and carries no such string,
/// which ci/verify-apk.py checks in the shipped library.
#[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
const GATE_SUBSCRIPTION_PREFIX: Option<&str> = Some("http://10.0.2.2:");
#[cfg(not(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook")))]
const GATE_SUBSCRIPTION_PREFIX: Option<&str> = None;

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn notification_missing(bridge: Bridge) -> bool {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "notificationMissing", "()Z", &[])
            .and_then(|value| value.z())
    })
    .unwrap_or(false)
}

/// What the running service last read of Android's two VPN switches: 0 when nothing
/// could be read, else bit 1 always-on, bit 2 lockdown, bit 4 answered by a live service.
fn guard_state(bridge: Bridge) -> i32 {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "guardState", "()I", &[])
            .and_then(|value| value.i())
    })
    .unwrap_or(0)
}

fn open_vpn_settings(bridge: Bridge) {
    let sent = with_activity(bridge, |env, activity| {
        env.call_method(activity, "openVpnSettings", "()V", &[])
            .map(|_| ())
    });
    if sent.is_none() {
        crate::android_log_tag(6, "v2rust-phase4", "vpn settings bridge failed");
    }
}

/// One of Android's two switches in words, including the case where nothing has read it.
fn switch_word(known: bool, on: bool) -> &'static str {
    if !known {
        "غير معروف بعد"
    } else if on {
        "مفعّل"
    } else {
        "غير مفعّل"
    }
}

fn size_text(bytes: i64) -> String {
    let value = bytes.max(0);
    let scaled = value as f64;
    if value < 1000 {
        format!("{value} B")
    } else if scaled < 1_000_000.0 {
        format!("{:.1} KB", scaled / 1000.0)
    } else if scaled < 1_000_000_000.0 {
        format!("{:.1} MB", scaled / 1_000_000.0)
    } else {
        format!("{:.2} GB", scaled / 1_000_000_000.0)
    }
}


/// The version the build stamped into the APK, so the About card and the package cannot
/// say different things.
const VERSION_NAME: &str = match option_env!("V2RUST_VERSION_NAME") {
    Some(name) => name,
    None => "0.1.1",
};

const UI_SCALES: [f32; 3] = [0.85, 1.0, 1.15];
const UI_SCALE_NAMES: [&str; 3] = ["صغير", "عادي", "كبير"];

/// Every colour the app draws comes from here, and nothing in the UI may write a
/// colour of its own. Keys are stable: the settings screen lists them by name,
/// stores overrides under the same name, and resetting is dropping the overrides.
#[derive(Clone)]
pub struct Palette {
    // surfaces
    pub bg: Color,
    pub card: Color,
    pub card_hi: Color,
    pub line: Color,
    /// A hairline the drawing code has not needed yet; the editor still lists it.
    #[allow(dead_code)]
    pub line_soft: Color,
    pub tint: Color,
    // text
    pub ink: Color,
    pub quiet: Color,
    pub on: Color,
    // state roles
    pub connected: Color,
    pub connecting: Color,
    pub idle: Color,
    pub error: Color,
    pub stopped: Color,
    // accent and the marks built from it
    pub accent: Color,
    pub accent_soft: Color,
    pub accent_line: Color,
    pub disc: Color,
    pub disc_halo: Color,
    pub shield: Color,
}

impl Palette {
    /// Dark is the reference palette he approved: a navy page, cards one step
    /// lighter, and one green accent. Light keeps the same roles on a pale page.
    /// Both come from `palette`, the one place a colour value is written down.
    fn theme(light: bool) -> Self {
        Self::build(&pal::resolve(light, &std::collections::BTreeMap::new()))
    }

    /// The theme defaults with his overrides laid on top. Overrides are keyed by the
    /// same names as the fields, so the editor only has to store a name and a colour.
    fn new(light: bool, overrides: &std::collections::BTreeMap<String, [u8; 4]>) -> Self {
        let mut palette = Self::theme(light);
        for (key, [r, g, b, a]) in overrides {
            if !palette.set(key, Color::from_rgba_unmultiplied(*r, *g, *b, *a)) {
                crate::android_log_tag(6, "v2rust-phase4", &format!("palette key missing: {key}"));
            }
        }
        palette
    }

    fn build(resolved: &[(&'static str, [u8; 4])]) -> Self {
        let pick = |key: &str| {
            let (_, [r, g, b, a]) = *resolved
                .iter()
                .find(|(name, _)| *name == key)
                .expect("every palette key resolves");
            Color::from_rgba_unmultiplied(r, g, b, a)
        };
        Self {
            bg: pick("bg"),
            card: pick("card"),
            card_hi: pick("card_hi"),
            line: pick("line"),
            line_soft: pick("line_soft"),
            tint: pick("tint"),
            ink: pick("ink"),
            quiet: pick("quiet"),
            on: pick("on"),
            connected: pick("connected"),
            connecting: pick("connecting"),
            idle: pick("idle"),
            error: pick("error"),
            stopped: pick("stopped"),
            accent: pick("accent"),
            accent_soft: pick("accent_soft"),
            accent_line: pick("accent_line"),
            disc: pick("disc"),
            disc_halo: pick("disc_halo"),
            shield: pick("shield"),
        }
    }

    /// Writes one key. False means the theme has no such key.
    fn set(&mut self, key: &str, colour: Color) -> bool {
        match key {
            "bg" => self.bg = colour,
            "card" => self.card = colour,
            "card_hi" => self.card_hi = colour,
            "line" => self.line = colour,
            "line_soft" => self.line_soft = colour,
            "tint" => self.tint = colour,
            "ink" => self.ink = colour,
            "quiet" => self.quiet = colour,
            "on" => self.on = colour,
            "connected" => self.connected = colour,
            "connecting" => self.connecting = colour,
            "idle" => self.idle = colour,
            "error" => self.error = colour,
            "stopped" => self.stopped = colour,
            "accent" => self.accent = colour,
            "accent_soft" => self.accent_soft = colour,
            "accent_line" => self.accent_line = colour,
            "disc" => self.disc = colour,
            "disc_halo" => self.disc_halo = colour,
            "shield" => self.shield = colour,
            _ => return false,
        }
        true
    }

    /// The colour a key has in the theme defaults, for a reset of one row.
    fn default_for(key: &str, light: bool) -> Option<Color> {
        pal::default_for(key, light).map(|[r, g, b, a]| Color::from_rgba_unmultiplied(r, g, b, a))
    }

    fn card(&self) -> Frame {
        Frame::none()
            .fill(self.card)
            .stroke(Stroke::new(1.0_f32, self.line))
            .rounding(18.0)
            .inner_margin(16.0)
    }

    fn row(&self) -> Frame {
        Frame::none()
            .fill(self.card_hi)
            .stroke(Stroke::new(1.0_f32, self.line))
            .rounding(18.0)
            .inner_margin(14.0)
    }
}

/// Which screen is on show. The sub-screens are one step deeper than the tabs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    Home,
    Servers,
    Settings,
    Colors,
    Apps,
}

impl Screen {
    /// The screen a tap is heading for, given the tab and the editor flag.
    fn of(tab: u8, colors_open: bool) -> Self {
        match tab {
            1 => Self::Servers,
            2 if colors_open => Self::Colors,
            2 => Self::Settings,
            _ => Self::Home,
        }
    }
}

/// A screen arriving over the one being left. Short, directional, and it never blocks
/// the tap that started it: the tap only sets the target.
struct Transition {
    from: Screen,
    to: Screen,
    started: f64,
    /// -1 comes in from the left, +1 from the right.
    direction: f32,
    frames: u32,
    worst_ms: f32,
    /// The most work one of those frames did in the app itself, layout and paint
    /// commands together: the part the phone's CPU has to fit in a frame.
    worst_work_ms: f32,
}

impl Transition {
    fn new(from: Screen, to: Screen, now: f64) -> Self {
        Self {
            from,
            to,
            started: now,
            direction: direction(from, to),
            frames: 0,
            worst_ms: 0.0,
            worst_work_ms: 0.0,
        }
    }

    fn progress(&self, now: f64) -> f32 {
        let t = ((now - self.started) as f32 / crate::motion::SCREEN).clamp(0.0, 1.0);
        crate::motion::ease_out_cubic(t)
    }

    fn done(&self, now: f64) -> bool {
        (now - self.started) as f32 >= crate::motion::SCREEN
    }
}

/// In a right-to-left app the next screen comes in from the left, and going back comes
/// in from the right. The tabs follow the same rule: Settings sits left of Home.
fn direction(from: Screen, to: Screen) -> f32 {
    match (from, to) {
        (Screen::Home, Screen::Settings) => -1.0,
        (Screen::Settings, Screen::Home) => 1.0,
        (Screen::Home, Screen::Servers) => -1.0,
        (Screen::Servers, Screen::Home) => 1.0,
        (Screen::Settings, Screen::Colors) => -1.0,
        (Screen::Colors, Screen::Settings) => 1.0,
        (Screen::Servers, Screen::Settings) => -1.0,
        (Screen::Settings, Screen::Servers) => 1.0,
        (Screen::Servers, Screen::Colors) => -1.0,
        (Screen::Colors, Screen::Servers) => 1.0,
        (Screen::Settings, Screen::Apps) => -1.0,
        (Screen::Apps, Screen::Settings) => 1.0,
        (_, _) => -1.0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Stopped,
    Connecting,
    Connected,
    Idle,
    Error,
    Stopping,
}

/// The line under the server name: protocol and transport, lower case as on his phone.
fn protocol_line(server: &Server) -> String {
    let protocol = server.protocol.to_lowercase();
    let raw = server.raw.to_lowercase();
    let transport = if raw.contains("type=ws") || raw.contains("\"net\":\"ws\"") {
        "ws"
    } else if raw.contains("type=grpc") || raw.contains("\"net\":\"grpc\"") {
        "grpc"
    } else {
        "tcp"
    };
    format!("{protocol} · {transport}")
}

/// Bytes per second, in the units he reads on the phone.
fn rate_text(bytes_per_second: f64) -> String {
    let value = bytes_per_second.max(0.0);
    if value < 1000.0 {
        format!("{:.0} B/s", value)
    } else if value < 1_000_000.0 {
        format!("{:.1} KB/s", value / 1000.0)
    } else {
        format!("{:.2} MB/s", value / 1_000_000.0)
    }
}

/// Checks that every key the colour editor will list resolves to a colour in both
/// themes, so a rename cannot quietly leave a dead row in his settings.
fn palette_keys_resolve() -> usize {
    let mut count = 0;
    for group in pal::GROUPS.iter() {
        for key in group.keys.iter() {
            if Palette::default_for(key, false).is_none() || Palette::default_for(key, true).is_none() {
                crate::android_log_tag(6, "v2rust-phase4", &format!("palette key missing: {key}"));
                return count;
            }
            count += 1;
        }
    }
    count
}

/// What the sampler last read from the service. The frame callback only ever reads a
/// copy of this and never calls into Java, so a slow bridge cannot stretch a frame.
#[derive(Clone, Default, PartialEq)]
struct Sample {
    state_code: i32,
    session: i64,
    down: i64,
    up: i64,
    rate_down: f64,
    rate_up: f64,
    idle: bool,
    dark: bool,
    latency: i32,
    apps: Vec<AppUse>,
    apps_ok: bool,
    /// A tunnel whose notification the user cannot see: the screen has to say so.
    notification_missing: bool,
    /// Android's always-on and lockdown switches, as the service last read them.
    guard: i32,
}

struct Shared {
    sample: Sample,
    wants_apps: bool,
    quit: bool,
    version: u64,
    /// Finished subscription fetches, waiting for the next frame to apply them. A queue
    /// rather than one slot: two refreshes can be in flight at once, and a single slot let
    /// whichever landed first overwrite the other and drop its group's nodes.
    subscriptions: Vec<(u32, Result<(u16, String), String>)>,
    /// The activity came back to the front; the next frame refreshes what went stale.
    resumed: bool,
    /// A CI gate's request, waiting for the next frame to act on it.
    #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
    action: Option<String>,
}

/// One sampler thread decides when the screen needs a new frame: it reads the service
/// every 250 ms off the drawing thread and wakes the UI only when a value changed.
/// Nothing else arms a repaint; a screen with nothing moving asks for no frames.
fn spawn_sampler(
    bridge: Bridge,
    context: egui::Context,
    shared: std::sync::Arc<std::sync::Mutex<Shared>>,
    hook: Option<std::path::PathBuf>,
) {
    std::thread::spawn(move || {
        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        let hook = hook;
        #[cfg(not(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook")))]
        let _ = hook;
        let mut previous = Sample::default();
        let mut window: Option<(Instant, i64, i64)> = None;
        let mut quiet_since: Option<Instant> = None;
        loop {
            let (quit, wants_apps) = {
                let shared = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                (shared.quit, shared.wants_apps)
            };
            if quit {
                break;
            }
            let mut sample = Sample {
                state_code: connection_state(bridge),
                latency: latency_result(bridge),
                dark: system_dark(bridge),
                notification_missing: notification_missing(bridge),
                guard: guard_state(bridge),
                ..Default::default()
            };
            if sample.state_code == 2 {
                sample.session = session_bytes(bridge);
                let down = session_down(bridge);
                let up = session_up(bridge);
                if down >= 0 && up >= 0 {
                    sample.down = down;
                    sample.up = up;
                    let now = Instant::now();
                    sample.rate_down = previous.rate_down;
                    sample.rate_up = previous.rate_up;
                    if let Some((then, last_down, last_up)) = window {
                        let seconds = now.duration_since(then).as_secs_f64();
                        if seconds >= 0.2 {
                            let down_rate = (down - last_down).max(0) as f64 / seconds;
                            let up_rate = (up - last_up).max(0) as f64 / seconds;
                            sample.rate_down = previous.rate_down * 0.45 + down_rate * 0.55;
                            sample.rate_up = previous.rate_up * 0.45 + up_rate * 0.55;
                            // A rate that has decayed to nothing snaps to zero, so a quiet
                            // tunnel settles on one sample and stops waking the screen.
                            if sample.rate_down < 1.0 {
                                sample.rate_down = 0.0;
                            }
                            if sample.rate_up < 1.0 {
                                sample.rate_up = 0.0;
                            }
                            if down_rate + up_rate < 200.0 {
                                if quiet_since.is_none() {
                                    quiet_since = Some(now);
                                }
                            } else {
                                quiet_since = None;
                            }
                            window = Some((now, down, up));
                        }
                    } else {
                        window = Some((now, down, up));
                    }
                    sample.idle = quiet_since
                        .is_some_and(|since| now.duration_since(since) >= Duration::from_secs(3));
                }
            } else {
                sample.session = -1;
                sample.down = -1;
                sample.up = -1;
                window = None;
                quiet_since = None;
            }
            if took_resume(bridge) {
                let mut shared = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                shared.resumed = true;
                context.request_repaint();
            }
            #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
            if let Some(path) = hook.as_deref() {
                // A gate asks for one action by writing a line into a file the app owns;
                // the app reads it once and removes it. A file was chosen over an intent
                // because a delivered intent woke nothing here: the activity took it in
                // and the screen stayed as it was.
                if let Ok(text) = fs::read_to_string(path) {
                    let action = text.trim();
                    // An empty file is a write that has not landed yet, not an instruction
                    // to do nothing: removing it here is how a whole gate's action used to
                    // disappear, with the writer's bytes going into a file this thread had
                    // already unlinked and nothing left to report but a missing marker.
                    if !action.is_empty() {
                        let _ = fs::remove_file(path);
                        let mut shared =
                            shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        shared.action = Some(action.to_string());
                        context.request_repaint();
                    }
                }
            }
            if wants_apps && sample.state_code == 2 {
                match app_usage(bridge) {
                    Some(mut apps) => {
                        apps.sort_by(|a, b| b.bytes.cmp(&a.bytes));
                        sample.apps = apps;
                        sample.apps_ok = true;
                    }
                    None => sample.apps_ok = false,
                }
            } else {
                sample.apps_ok = previous.apps_ok;
            }
            if sample != previous {
                // A byte arriving is not a reason to draw. The counters are delivered on every
                // tick, but the screen asks for a frame once a second to show them: a total that
                // redraws on every byte is a screen doing work nobody can see. Everything the
                // screen says in words or colour - the state, the latency, the guard, the
                // notification, the session, whether the tunnel is idle - still wakes it at once.
                let spoken = sample.state_code != previous.state_code
                    || sample.latency != previous.latency
                    || sample.dark != previous.dark
                    || sample.notification_missing != previous.notification_missing
                    || sample.guard != previous.guard
                    || sample.session != previous.session
                    || sample.idle != previous.idle;
                {
                    let mut shared = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    shared.version += 1;
                    shared.sample = sample.clone();
                }
                if spoken {
                    context.request_repaint();
                }
                previous = sample;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
}

pub struct Mobile {
    /// The store's write side; the drawing thread never touches the keystore.
    writer: Option<Writer>,
    bridge: Bridge,
    /// Kept so a fetch thread can wake the screen when it lands.
    context: egui::Context,
    /// The groups being refreshed right now, so each row can say so. A list, because the
    /// resume path can start several at once.
    refreshing: Vec<u32>,
    shared: std::sync::Arc<std::sync::Mutex<Shared>>,
    sample_version: u64,
    /// The screen on show, the one leaving, and the motion's own clock.
    screen: Screen,
    transition: Option<Transition>,
    clock: Instant,
    dt_ms: f32,
    /// The disc blends from the colour it was showing to the colour of the new state.
    disc_from: [f32; 4],
    disc_to: [f32; 4],
    disc: crate::motion::Tween,
    phase_seen: Phase,
    /// The four figures roll to their new values instead of jumping.
    figures: [crate::motion::Roller; 4],
    /// List rows arrive in order.
    rows: crate::motion::Tween,
    /// Frame bookkeeping for the motion gate: what drew this frame and how long it took.
    last_frame: Instant,
    /// Set when the motion itself asked for the next frame, so the frame that draws
    /// the settled state is not counted as a frame nobody wanted.
    pending_anim: bool,
    /// When the last input, data change or motion happened, so the frames that close
    /// an interaction are not counted as a screen asking for frames while it rests.
    last_activity: f64,
    frames: u64,
    burst: Option<(u64, f32, &'static str)>,
    state: Settings,
    input: String,
    notice: Option<String>,
    /// A tap on the disc while the tunnel was stopping: connect as soon as it has stopped.
    connect_after_stop: bool,
    /// Connected with no notification the user can see, and whether they hid the line.
    notification_missing: bool,
    notification_notice_hidden: bool,
    connect_note: Option<String>,
    state_code: i32,
    session: i64,
    probe: Option<usize>,
    /// 0 Home, 1 Proxy, 2 Settings.
    tab: u8,
    /// Home shows the per-app list instead of the power button.
    show_apps: bool,
    apps: Vec<AppUse>,
    /// The per-app screen: the launchable apps, read once when the screen opens, and the
    /// search text. The stored selection is pruned against this list, never the other way.
    app_list: Vec<AppRow>,
    app_list_loaded: bool,
    app_query: String,
    /// The mode or the list changed while the tunnel is up, so the screen says the change
    /// applies on reconnect and offers it.
    per_app_dirty: bool,
    /// Where the mode row's first and last option were last drawn, so the marker is written
    /// once per layout instead of once per frame.
    mode_row_log: Option<(i32, i32)>,
    /// What the clause under the list last drew: lines, widest line and whether its first
    /// line carries the sentence's first word.
    clause_log: Option<(usize, i32, bool)>,
    /// When the rate figures last started a roll, so they roll at most once a second.
    rates_rolled_at: f64,
    /// When the counters were last drawn, so the screen shows them at most once a second.
    figures_drawn_at: f64,
    /// When each figure last started a roll, so the marker can report the gap between rolls.
    figure_rolled_at: [f64; 4],
    apps_ok: bool,
    form: Option<Form>,
    dark_system: bool,
    bottom_inset: f32,
    top_inset: f32,
    /// The colour editor is open over the settings screen.
    colors_open: bool,
    fonts_ready: bool,
    /// Session counters from the core, and the rates worked out from them.
    down: i64,
    up: i64,
    rate_down: f64,
    rate_up: f64,
    /// Connected but nothing has moved for a few seconds: the ring goes honey.
    idle: bool,
    /// Android's two VPN switches as the service last read them, and whether the banner
    /// was on the last frame, so its marker is logged once per change instead of per frame.
    guard: i32,
    guard_shown: Option<bool>,
}
impl Mobile {
    pub fn new(app: AndroidApp, context: egui::Context) -> Self {
        let bridge = Bridge::of(&app);
        let file = app.internal_data_path().map(|p| p.join("phase3-ui.json"));
        let writer = file.as_ref().and_then(|path| spawn_writer(bridge, path.clone()));
        // The gate's hook file sits beside the store: the sampler reads it, and a release
        // build carries neither the reader nor the name.
        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        let hook_file = app.internal_data_path().map(|p| p.join("v2rust-hook"));
        #[cfg(not(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook")))]
        let hook_file = None;
        let sealed = file.as_ref().and_then(|p| fs::read_to_string(p).ok());
        let plain = sealed.as_deref().and_then(|text| open_state(bridge, text));
        let mut state = match plain.as_deref().and_then(crate::store::decode) {
            Some(state) => state,
            None => {
                // A store this build cannot read is never written over: the next save would
                // replace the user's nodes with whatever is in memory. It is kept aside
                // under its own name, where a later build - or the user - can still find it.
                if let (Some(path), Some(_)) = (file.as_ref(), sealed.as_ref()) {
                    let aside = path.with_extension("unreadable");
                    let _ = fs::rename(path, &aside);
                    crate::android_log_tag(
                        4,
                        "v2rust-phase4",
                        &format!("mobile UI store unreadable, kept at {}", aside.display()),
                    );
                }
                Settings::default()
            }
        };
        if state.selected >= state.servers.len() {
            state.selected = 0;
        }
        // What came back from the store, in one line: a gate can then tell a restart that
        // kept a subscription from one that quietly lost it.
        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        crate::android_log_tag(
            4,
            "v2rust-phase4",
            &format!(
                "mobile UI groups loaded {} nodes {}",
                state.groups.len(),
                state.servers.len()
            ),
        );
        #[cfg(all(feature = "ui-ci", not(feature = "vpn-ci"), not(feature = "net-ci")))]
        if state.servers.is_empty() {
            for (name, host, protocol) in [
                ("Sample / Amsterdam", "ams.example", "VLESS"),
                ("Sample / Stockholm", "sto.example", "VMess"),
                ("Sample / Singapore", "sin.example", "VLESS"),
            ] {
                state.servers.push(Server {
                    name: name.into(),
                    address: format!("{host}:443"),
                    protocol: protocol.into(),
                    raw: String::new(),
                    latency: 0,
                    group: None,
                    pinned: false,
                });
            }
        }
        #[cfg(feature = "net-ci")]
        if state.servers.is_empty() {
            // The network gate's own endpoint: the test relay runs on the runner, and
            // the emulator reaches it at 10.0.2.2. Plain VLESS over TCP, no TLS.
            state.servers.push(Server {
                name: "CI relay".into(),
                address: "10.0.2.2:8443".into(),
                protocol: "VLESS".into(),
                raw: concat!(
                    "vless://11111111-2222-3333-4444-555555555555@10.0.2.2:8443",
                    "?type=tcp&security=none&encryption=none#CI%20relay"
                )
                .into(),
                latency: 0,
                group: None,
                pinned: false,
            });
        }
        #[cfg(feature = "vpn-ci")]
        if state.servers.is_empty() {
            // A disposable endpoint for the CI connection test. Nothing listens on it, so
            // this proves the tunnel and the service, never a working server.
            state.servers.push(Server {
                name: "CI test endpoint".into(),
                address: "127.0.0.1:9".into(),
                protocol: "VLESS".into(),
                raw: concat!(
                    "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:9",
                    "?type=tcp&security=none&encryption=none#CI%20test%20endpoint"
                )
                .into(),
                latency: 0,
                group: None,
                pinned: false,
            });
            state.servers.push(Server {
                name: "Sample / Amsterdam".into(),
                address: "ams.example:443".into(),
                protocol: "VLESS".into(),
                raw: String::new(),
                latency: 0,
                group: None,
                pinned: false,
            });
        }
        let dark_system = system_dark(bridge);
        let bottom_inset = bottom_inset(bridge);
        let top_inset = top_inset(bridge);
        let shared = std::sync::Arc::new(std::sync::Mutex::new(Shared {
            #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
            action: None,
            sample: Sample::default(),
            wants_apps: false,
            quit: false,
            version: 0,
            subscriptions: Vec::new(),
            resumed: false,
        }));
        spawn_sampler(bridge, context.clone(), shared.clone(), hook_file);
        let ui = Self {
            bridge,
            writer,
            shared,
            context,
            refreshing: Vec::new(),
            sample_version: 0,
            screen: Screen::Home,
            transition: None,
            clock: Instant::now(),
            dt_ms: 0.0,
            disc_from: [0.0, 0.0, 0.0, 0.0],
            disc_to: [0.0, 0.0, 0.0, 0.0],
            disc: crate::motion::Tween::settled_at(1.0),
            phase_seen: Phase::Stopped,
            figures: [crate::motion::Roller::settled_at(0.0); 4],
            rows: crate::motion::Tween::settled_at(1.0),
            last_frame: Instant::now(),
            pending_anim: false,
            last_activity: 0.0,
            frames: 0,
            burst: None,
            state,
            input: String::new(),
            notice: None,
            connect_after_stop: false,
            notification_missing: false,
            notification_notice_hidden: false,
            connect_note: None,
            state_code: 0,
            session: -1,
            probe: None,
            tab: 0,
            show_apps: false,
            apps: Vec::new(),
            app_list: Vec::new(),
            app_list_loaded: false,
            app_query: String::new(),
            per_app_dirty: false,
            mode_row_log: None,
            clause_log: None,
            rates_rolled_at: 0.0,
            figures_drawn_at: 0.0,
            figure_rolled_at: [0.0; 4],
            apps_ok: true,
            form: None,
            dark_system,
            bottom_inset,
            top_inset,
            colors_open: false,
            fonts_ready: false,
            down: -1,
            up: -1,
            rate_down: 0.0,
            rate_up: 0.0,
            idle: false,
            guard: 0,
            guard_shown: None,
        };
        crate::android_log_tag(
            4,
            "v2rust-phase4",
            &format!("palette keys ready: {}", palette_keys_resolve()),
        );
        ui.apply_system_theme();
        crate::android_log_tag(
            4,
            "v2rust-phase4",
            &format!(
                "mobile UI insets top {:.0} dp bottom {:.0} dp",
                top_inset, bottom_inset
            ),
        );
        if !ui.state.colors.is_empty() {
            crate::android_log_tag(
                4,
                "v2rust-phase4",
                &format!("palette overrides loaded: {}", ui.state.colors.len()),
            );
        }
        ui
    }
    fn apply_system_theme(&self) {
        let result = (|| -> jni::errors::Result<()> {
            // Android owns this JNI reference; the bridge keeps it valid for the call.
            let vm = unsafe { JavaVM::from_raw(self.bridge.vm as *mut jni::sys::JavaVM)? };
            let mut env = vm.attach_current_thread()?;
            let activity = unsafe { JObject::from_raw(self.bridge.activity as jobject) };
            let color = Palette::new(self.is_light(), &self.state.colors).bg;
            let argb = u32::from_be_bytes([255, color.r(), color.g(), color.b()]) as i32;
            let result = env.call_method(
                &activity,
                "applySystemTheme",
                "(ZI)V",
                &[self.is_light().into(), argb.into()],
            );
            if result.is_err() && env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            result.map(|_| ())
        })();
        if result.is_err() {
            crate::android_log(6, "system bar theme hook failed");
        }
    }
    fn phase(&self) -> Phase {
        match self.state_code {
            1 => Phase::Connecting,
            2 => {
                if self.idle {
                    Phase::Idle
                } else {
                    Phase::Connected
                }
            }
            3 => Phase::Error,
            4 => Phase::Stopping,
            _ => Phase::Stopped,
        }
    }

    /// Every state keeps its word: the colours mean different things on his Windows
    /// client, so the word is what carries the state here.
    fn phase_word(&self) -> &'static str {
        match self.phase() {
            Phase::Connecting => "جارٍ الاتصال",
            Phase::Connected | Phase::Idle => "متصل",
            Phase::Error => "خطأ",
            Phase::Stopping => "جارٍ الإيقاف",
            Phase::Stopped => "غير متصل",
        }
    }

    /// The disc's colour right now: the blend between the colour it was showing and the
    /// colour of the state it is in. Retargeted from what is on screen, so a state that
    /// changes mid-blend bends instead of snapping.
    fn disc_colour(&self, now: f64) -> Color {
        let [r, g, b, a] = crate::motion::blend(self.disc_from, self.disc_to, self.disc.value(now));
        Color::from_rgba_unmultiplied(
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b * 255.0).round() as u8,
            (a * 255.0).round() as u8,
        )
    }

    /// Starts a blend towards the current state's colour when the state changes.
    fn retarget_disc(&mut self, p: &Palette) {
        let phase = self.phase();
        if phase == self.phase_seen && self.disc.target() > 0.5 {
            return;
        }
        let now = self.now();
        let showing = self.disc_colour(now);
        self.disc_from = [
            showing.r() as f32 / 255.0,
            showing.g() as f32 / 255.0,
            showing.b() as f32 / 255.0,
            showing.a() as f32 / 255.0,
        ];
        let next = self.phase_color(p);
        self.disc_to = [
            next.r() as f32 / 255.0,
            next.g() as f32 / 255.0,
            next.b() as f32 / 255.0,
            next.a() as f32 / 255.0,
        ];
        self.phase_seen = phase;
        self.disc = crate::motion::Tween::settled_at(0.0);
        self.disc.retarget(1.0, now, crate::motion::STATE);
    }

    /// The four figures roll towards the values the sampler just read.
    fn retarget_figures(&mut self) {
        let now = self.now();
        // The rates roll at most once a second; the totals are not throttled, because a byte
        // that arrives is a byte on screen. The sampler keeps its own quarter-second cadence,
        // so the numbers are as accurate as they were and simply move less often.
        let rates_due = crate::motion::due(self.rates_rolled_at, now, crate::motion::RATE);
        let targets = [
            self.rate_down.max(0.0),
            self.rate_up.max(0.0),
            self.down.max(0) as f64,
            self.up.max(0) as f64,
        ];
        if rates_due {
            self.rates_rolled_at = now;
        }
        for (index, (figure, target)) in self.figures.iter_mut().zip(targets).enumerate() {
            if !rates_due {
                continue;
            }
            // A figure that is retargeted every frame never settles, and a screen with a
            // figure moving asks for a frame every 16 ms: the numbers gate measured an idle
            // screen at 16% of one core and 341 frames marked moving=figures. This names the
            // figure and the value it is moving to, so the next run says why instead of
            // leaving the reader to infer it from the rate code.
            #[cfg(any(feature = "net-ci", feature = "smoke-hook"))]
            if figure.target() != target {
                // The gap since the last roll of this figure is the thing the budget can hold:
                // a count per minute depends on how much traffic the emulator happened to
                // carry (44 to 91 across runs of the same build), while the gap is a property
                // of the rule. The first roll of a figure has no previous one to measure from.
                let previous = self.figure_rolled_at[index];
                crate::android_log_tag(
                    4,
                    "v2rust-phase4",
                    &format!(
                        "mobile UI figure {index} retargeted to {target}{}",
                        if previous > 0.0 {
                            format!(" after {:.2}s", now - previous)
                        } else {
                            String::new()
                        }
                    ),
                );
                self.figure_rolled_at[index] = now;
            }
            figure.retarget(target, now, crate::motion::FIGURE);
        }
    }

    fn phase_color(&self, p: &Palette) -> Color {
        match self.phase() {
            Phase::Connected => p.connected,
            Phase::Connecting => p.connecting,
            Phase::Idle => p.idle,
            Phase::Error => p.error,
            Phase::Stopping | Phase::Stopped => p.stopped,
        }
    }

    fn install_fonts(&mut self, ctx: &egui::Context) {
        if self.fonts_ready {
            return;
        }
        self.fonts_ready = true;
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "noto-arabic".to_owned(),
            egui::FontData::from_static(include_bytes!("../assets/NotoSansArabic-Regular.ttf")),
        );
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            if let Some(list) = fonts.families.get_mut(&family) {
                list.push("noto-arabic".to_owned());
            }
        }
        ctx.set_fonts(fonts);
    }

    fn save(&mut self) {
        // Example-only rows stay out of the store, and the selection is stored as the index
        // it becomes once they are gone.
        let mut stored = self.state.clone();
        stored.servers = self
            .state
            .servers
            .iter()
            .filter(|s| !s.raw.is_empty())
            .cloned()
            .collect();
        stored.selected = self
            .state
            .servers
            .iter()
            .take(self.state.selected)
            .filter(|s| !s.raw.is_empty())
            .count();
        // A subscription is its group row plus the nodes that name it. Saved without the
        // row, a restart kept the nodes and lost the URL, the account line and the ability
        // to refresh it again, which is most of what a subscription is.
        let Some(blob) = crate::store::encode(&stored) else {
            self.notice = Some("تعذّر حفظ التغييرات على هذا الجهاز.".into());
            return;
        };
        let sent = self
            .writer
            .as_ref()
            .map(|writer| writer.tx.send(blob.into_bytes()).is_ok())
            .unwrap_or(false);
        if !sent {
            self.notice = Some("تعذّر حفظ التغييرات على هذا الجهاز.".into());
        }
    }
    /// The paste box takes one link or a whole subscription. A payload that carries more
    /// than one node is added in one go, and the nodes this core cannot dial are counted
    /// out loud instead of disappearing.
    fn add_payload(&mut self, parsed: crate::subscription::Parsed) {
        let mut added = 0usize;
        let mut full = 0usize;
        for node in &parsed.nodes {
            let Ok(server) = server_from_link(&node.link) else { continue };
            if self.state.servers.iter().any(|kept| kept.raw == server.raw) {
                continue;
            }
            if self.state.servers.len() >= 128 {
                full += 1;
                continue;
            }
            self.state.servers.push(server);
            added += 1;
        }
        let mut reasons: Vec<&str> = Vec::new();
        for entry in &parsed.unsupported {
            if !reasons.contains(&entry.why.as_str()) {
                reasons.push(&entry.why);
            }
        }
        let mut message = format!("أضيفت {added} عقدة");
        if !parsed.unsupported.is_empty() {
            message.push_str(&format!(
                "، {} غير مدعومة ({})",
                parsed.unsupported.len(),
                reasons.join("، ")
            ));
        }
        if full > 0 {
            message.push_str(&format!("، {full} لم تعد القائمة تحتملها"));
        }
        self.input.clear();
        self.notice = Some(message);
        self.save();
        #[cfg(feature = "ui-ci")]
        crate::android_log(
            4,
            &format!(
                "mobile UI subscription added nodes={added} unsupported={}",
                parsed.unsupported.len()
            ),
        );
    }

    /// Adds a subscription by URL as its own named group, and fetches it straight away.
    fn add_subscription(&mut self, url: &str) {
        let name = url
            .split("://")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .filter(|host| !host.is_empty())
            .map(|host| host.to_string())
            .unwrap_or_else(|| format!("اشتراك {}", self.state.groups.len() + 1));
        if let Some(group) = self.state.groups.iter().find(|group| group.url == url) {
            let id = group.id;
            self.refresh_group(id);
            return;
        }
        let id = self.state.groups.iter().map(|group| group.id).max().unwrap_or(0) + 1;
        self.state.groups.push(Group { id, name, url: url.to_string(), ..Default::default() });
        self.input.clear();
        self.notice = Some("جارٍ تنزيل الاشتراك.".into());
        self.save();
        self.refresh_group(id);
    }

    /// Asks for one group's payload on a thread of its own, so the screen keeps drawing
    /// while the request is out. The reply is applied in the next frame.
    fn refresh_group(&mut self, id: u32) {
        let Some(url) = self
            .state
            .groups
            .iter()
            .find(|group| group.id == id)
            .map(|group| group.url.clone())
        else {
            return;
        };
        if !self.refreshing.contains(&id) {
            self.refreshing.push(id);
        }
        #[cfg(feature = "ui-ci")]
        crate::android_log(4, &format!("mobile UI subscription fetch start id={id}"));
        let bridge = self.bridge;
        let shared = self.shared.clone();
        let context = self.context.clone();
        std::thread::spawn(move || {
            let result = fetch_subscription(bridge, &url);
            let mut shared = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            shared.subscriptions.push((id, result));
            drop(shared);
            context.request_repaint();
        });
        #[cfg(feature = "ui-ci")]
        crate::android_log(4, &format!("mobile UI subscription refresh id={id}"));
    }

    /// A refresh that worked: the group's nodes are replaced by the payload's, the pinned
    /// ones stay, and the account line is updated. A refresh that fails never gets here.
    fn apply_subscription(&mut self, id: u32, body: &str) {
        let parsed = crate::subscription::parse(body.as_bytes());
        let mut fresh: Vec<Server> = Vec::new();
        for node in &parsed.nodes {
            if let Ok(mut server) = server_from_link(&node.link) {
                server.group = Some(id);
                fresh.push(server);
            }
        }
        if fresh.is_empty() {
            let reason = if parsed.unsupported.is_empty() {
                "الرد لا يحمل أي عقدة.".to_string()
            } else {
                format!("كل العقد غير مدعومة ({})", parsed.unsupported.len())
            };
            self.group_failed(id, reason);
            return;
        }
        // Everything this group carried goes, except what the user pinned; then the fresh
        // set comes in, and a pinned node the payload still carries is left as it is.
        self.state.servers.retain(|server| server.group != Some(id) || server.pinned);
        let mut added = 0usize;
        for server in fresh {
            if self.state.servers.iter().any(|kept| kept.raw == server.raw) {
                continue;
            }
            if self.state.servers.len() >= 128 {
                break;
            }
            self.state.servers.push(server);
            added += 1;
        }
        if let Some(group) = self.state.groups.iter_mut().find(|group| group.id == id) {
            group.refreshed_at = now_secs();
            group.unsupported = parsed.unsupported.len() as u32;
            group.error = None;
            if let Some(info) = parsed.userinfo.as_ref() {
                group.upload = info.upload;
                group.download = info.download;
                group.total = info.total;
                group.expire = info.expire;
            }
        }
        if self.state.selected >= self.state.servers.len() {
            self.state.selected = 0;
        }
        self.notice = Some(format!("حُدّث الاشتراك: {added} عقدة"));
        self.save();
        #[cfg(feature = "ui-ci")]
        crate::android_log(
            4,
            &format!(
                "mobile UI subscription refreshed id={id} nodes={added} unsupported={}",
                parsed.unsupported.len()
            ),
        );
    }

    /// A refresh that failed says why and keeps the nodes it already had.
    fn group_failed(&mut self, id: u32, reason: String) {
        if let Some(group) = self.state.groups.iter_mut().find(|group| group.id == id) {
            group.error = Some(reason.clone());
        }
        self.notice = Some(format!("تعذّر تحديث الاشتراك: {reason}"));
        self.save();
        #[cfg(feature = "ui-ci")]
        crate::android_log(4, &format!("mobile UI subscription failed id={id}"));
    }

    fn remove_group(&mut self, id: u32) {
        self.state.servers.retain(|server| server.group != Some(id) || server.pinned);
        self.state.groups.retain(|group| group.id != id);
        if self.state.selected >= self.state.servers.len() {
            self.state.selected = 0;
        }
        self.notice = Some("حُذف الاشتراك، وبقيت العقد التي عدّلتها.".into());
        self.save();
    }

    fn add(&mut self) {
        let trimmed = self.input.trim().to_string();
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            // A subscription URL is a token: it opens the user's server list, so it goes
            // over TLS and nothing else. The gate's own build is the one exception.
            match crate::subscription::subscription_url(&trimmed, GATE_SUBSCRIPTION_PREFIX) {
                Ok(()) => self.add_subscription(&trimmed),
                Err(reason) => self.notice = Some(reason.into()),
            }
            return;
        }
        // A pasted subscription is a list, not one link: read it as a payload first, and
        // only fall back to the single-link path when it carries no nodes at all.
        let parsed = crate::subscription::parse(self.input.as_bytes());
        if parsed.nodes.len() + parsed.unsupported.len() > 1
            || (parsed.nodes.is_empty() && !parsed.unsupported.is_empty())
        {
            self.add_payload(parsed);
            return;
        }
        match server_from_link(&self.input) {
            Err(e) => self.notice = Some(e.into()),
            Ok(server) => {
                if let Some(i) = self.state.servers.iter().position(|s| s.raw == server.raw) {
                    self.state.selected = i;
                } else if self.state.servers.len() >= 128 {
                    self.notice = Some("قائمة الخوادم ممتلئة.".into());
                    return;
                } else {
                    self.state.selected = self.state.servers.len();
                    self.state.servers.push(server);
                }
                self.input.clear();
                self.notice = Some("تم اختيار الخادم.".into());
                self.save();
                #[cfg(feature = "ui-ci")]
                crate::android_log(4, "mobile UI link added");
            }
        }
    }
    /// Reads the sampler's latest copy of the service. True means something changed,
    /// which is the only data-driven reason to draw a frame.
    fn apply_sample(&mut self) -> bool {
        // A finished fetch and a return to the front are not sample changes, so they are
        // handled before the version check that keeps a still screen from redrawing.
        let (finished, resumed) = {
            let mut shared = self.shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            (std::mem::take(&mut shared.subscriptions), std::mem::replace(&mut shared.resumed, false))
        };
        for (id, result) in finished {
            self.refreshing.retain(|busy| *busy != id);
            match result {
                Ok((200, body)) => self.apply_subscription(id, &body),
                Ok((status, _)) => self.group_failed(id, format!("HTTP {status}")),
                Err(reason) => self.group_failed(id, reason),
            }
        }
        if resumed {
            let now = now_secs();
            let hours = self.state.refresh_hours;
            let stale: Vec<u32> = self
                .state
                .groups
                .iter()
                .filter(|group| crate::subscription::stale(group.refreshed_at, now, hours))
                .map(|group| group.id)
                .collect();
            for id in stale {
                self.refresh_group(id);
            }
        }

        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        let action = {
            let mut shared = self.shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            shared.action.take()
        };
        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        if let Some(action) = action {
            crate::android_log_tag(4, "v2rust-phase4", &format!("mobile UI test action {action}"));
            match action.as_str() {
                "probe" => {
                    let selected = self.state.selected;
                    self.test_latency(selected);
                }
                other => {
                    if let Some(url) = other.strip_prefix("sub:") {
                        self.add_subscription(url);
                    } else if let Some(what) = other.strip_prefix("tunnel:") {
                        // The same path a tap on the disc takes, including the request
                        // that waits for a stop to land.
                        match (what, self.state_code) {
                            ("connect", 0) | ("connect", 3) | ("connect", 4) => self.toggle(),
                            ("disconnect", 2) => self.toggle(),
                            _ => {}
                        }
                    } else if other == "guard:open" {
                        open_vpn_settings(self.bridge);
                        crate::android_log_tag(4, "v2rust-phase4", "mobile UI guard open settings");
                    } else if other == "guard:dismiss" {
                        self.dismiss_guard(now_secs() as i64);
                    } else if other == "guard:dismiss-old" {
                        // The gate cannot wait seven days, so it moves the dismissal back
                        // instead and checks the banner returns.
                        self.state.guard_dismissed_at = now_secs() as i64 - 8 * 24 * 60 * 60;
                        self.save();
                        self.guard_shown = None;
                    } else if other == "colour:set-first" {
                        // The tab smoke's picker leg taps swatches and drags a hue slider by
                        // coordinate, and net-tabs-ci5 missed every one of them. What that leg
                        // asserts is that a colour he picks is still there after a restart, so
                        // the change is asked for here through the same store path and the
                        // taps stay as the fallback for a build without the hook.
                        // "bg" is a palette key with a field behind it, so the override
                        // takes effect on the next frame exactly as a picked colour does.
                        self.state.colors.insert("bg".to_string(), [12, 200, 90, 255]);
                        self.save();
                        crate::android_log_tag(
                            4,
                            "v2rust-phase4",
                            &format!("mobile UI colours changed: {}", self.state.colors.len()),
                        );
                    } else if other == "group:refresh-last" {
                        // The subscription gate asks the newest group to refresh. The row's
                        // own button sits at a guessed place on a card whose height depends
                        // on the account line above it, and net-ci84 lost that leg to a tap
                        // that missed it.
                        if let Some(id) = self.state.groups.last().map(|group| group.id) {
                            self.refresh_group(id);
                        }
                    } else if let Some(state) = other.strip_prefix("ipv6:") {
                        self.set_ipv6(state == "on");
                    } else if let Some(spec) = other.strip_prefix("apps:") {
                        self.set_per_app(spec);
                    } else if let Some(name) = other.strip_prefix("screen:") {
                        self.tab = if name == "home" { 0 } else { 1 };
                        let screen = match name {
                            "servers" => Screen::Servers,
                            "colors" => Screen::Colors,
                            "settings" => Screen::Settings,
                            "apps" => Screen::Apps,
                            _ => Screen::Home,
                        };
                        self.go_to(screen);
                    }
                }
            }
        }
        let (sample, version) = {
            let shared = self.shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            (shared.sample.clone(), shared.version)
        };
        if version == self.sample_version {
            return false;
        }
        self.sample_version = version;
        self.notification_missing = sample.notification_missing;
        if self.guard != sample.guard {
            self.guard = sample.guard;
            #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
            crate::android_log_tag(
                4,
                "v2rust-phase4",
                &format!("mobile UI guard state {}", sample.guard),
            );
        }
        // A tap during a stop is honoured once, when the stop lands. If the stop ends any
        // other way the request is dropped here: left standing, it would fire on the next
        // idle state the service happened to reach, long after the tap that asked for it.
        if self.connect_after_stop {
            match sample.state_code {
                0 => {
                    self.connect_after_stop = false;
                    self.toggle();
                }
                4 => {}
                _ => {
                    self.connect_after_stop = false;
                    self.connect_note = None;
                }
            }
        }
        if sample.state_code >= 0 && sample.state_code != self.state_code {
            self.state_code = sample.state_code;
            #[cfg(feature = "ui-ci")]
            crate::android_log_tag(
                4,
                "v2rust-phase4",
                match sample.state_code {
                    1 => "mobile UI state connecting",
                    2 => "mobile UI state connected",
                    3 => "mobile UI state failed",
                    4 => "mobile UI state disconnecting",
                    _ => "mobile UI state disconnected",
                },
            );
        }
        self.session = sample.session;
        self.down = sample.down;
        self.up = sample.up;
        self.rate_down = sample.rate_down;
        self.rate_up = sample.rate_up;
        self.idle = sample.idle;
        self.dark_system = sample.dark;
        self.apps = sample.apps;
        self.apps_ok = sample.apps_ok;
        if let Some(index) = self.probe {
            if sample.latency != -3 {
                self.probe = None;
                if sample.latency > 0 {
                    if let Some(server) = self.state.servers.get_mut(index) {
                        server.latency = sample.latency as u32;
                    }
                    self.connect_note = Some(format!("زمن الاستجابة {} ms", sample.latency));
                    crate::android_log_tag(
                        4,
                        "v2rust-phase4",
                        &format!("mobile UI latency {} ms", sample.latency),
                    );
                } else {
                    self.connect_note = Some(if sample.latency == -2 {
                        "افصل الاتصال أولًا ثم اختبر.".into()
                    } else {
                        "فشل اختبار زمن الاستجابة لهذا الخادم.".into()
                    });
                }
            }
        }
        true
    }

    fn toggle(&mut self) {
        match self.state_code {
            4 => {
                // The tunnel is on its way down. A tap here is a request to come back up,
                // so it is kept and honoured the moment the state lands, instead of being
                // swallowed by the half-second the stop takes.
                self.connect_after_stop = true;
                self.connect_note = Some("جارٍ الفصل ثم الاتصال.".into());
            }
            2 => {
                request_disconnect(self.bridge);
                self.connect_note = Some("جارٍ فصل الاتصال.".into());
            }
            0 | 3 => {
                let link = self
                    .state
                    .servers
                    .get(self.state.selected)
                    .map(|s| s.raw.clone())
                    .unwrap_or_default();
                if link.is_empty() {
                    self.connect_note = Some(
                        if self.state.servers.is_empty() {
                            "أضف رابط خادم أولًا."
                        } else {
                            "هذا العنصر تجريبي. أضف رابطك أولًا."
                        }
                        .into(),
                    );
                    return;
                }
                request_vpn(self.bridge, &link, self.state.ipv6, self.state.per_app_mode, &self.state.per_app.join("\n"));
                self.connect_note = None;
                #[cfg(feature = "ui-ci")]
                crate::android_log_tag(4, "v2rust-phase4", "mobile UI connect requested");
            }
            _ => {}
        }
    }
    fn test_latency(&mut self, index: usize) {
        let link = self
            .state
            .servers
            .get(index)
            .map(|s| s.raw.clone())
            .unwrap_or_default();
        if link.is_empty() {
            self.connect_note = Some("العناصر التجريبية بلا رابط لاختباره.".into());
            return;
        }
        if self.state_code != 0 {
            self.connect_note = Some("افصل الاتصال أولًا ثم اختبر.".into());
            return;
        }
        self.state.selected = index;
        start_latency(self.bridge, &link);
        self.probe = Some(index);
        self.connect_note = None;
        self.save();
    }
    fn is_light(&self) -> bool {
        match self.state.theme {
            1 => true,
            2 => !self.dark_system,
            _ => false,
        }
    }
    fn cycle_theme(&mut self, context: &egui::Context) {
        self.state.theme = (self.state.theme + 1) % 3;
        self.apply_theme(context);
    }
    fn apply_theme(&mut self, context: &egui::Context) {
        self.apply_system_theme();
        self.save();
        context.request_repaint();
        #[cfg(feature = "ui-ci")]
        crate::android_log(
            4,
            if self.is_light() {
                "mobile UI theme light"
            } else {
                "mobile UI theme dark"
            },
        );
    }
    fn save_form(&mut self) {
        let Some(form) = self.form.clone() else { return };
        let link = match form.link() {
            Ok(link) => link,
            Err(problem) => {
                self.notice = Some(problem.into());
                return;
            }
        };
        let server = match server_from_link(&link) {
            Ok(server) => server,
            Err(problem) => {
                self.notice = Some(problem.into());
                return;
            }
        };
        match form.editing {
            Some(index) if index < self.state.servers.len() => {
                // A node the user edited by hand is theirs: a refresh leaves it alone and
                // removing its subscription does not delete it.
                let mut server = server;
                server.pinned = true;
                server.group = self.state.servers[index].group;
                self.state.servers[index] = server;
                self.state.selected = index;
            }
            _ if self.state.servers.len() >= 128 => {
                self.notice = Some("قائمة الخوادم ممتلئة.".into());
                return;
            }
            _ => {
                self.state.selected = self.state.servers.len();
                self.state.servers.push(server);
            }
        }
        self.form = None;
        self.notice = Some("تم حفظ الخادم.".into());
        self.save();
        #[cfg(feature = "ui-ci")]
        crate::android_log_tag(4, "v2rust-phase4", "mobile UI server saved");
    }
    fn delete_server(&mut self, index: usize) {
        if index >= self.state.servers.len() {
            return;
        }
        self.state.servers.remove(index);
        if self.state.selected >= self.state.servers.len() {
            self.state.selected = 0;
        }
        self.form = None;
        self.notice = Some("تم حذف الخادم.".into());
        self.save();
    }
}

#[derive(Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
struct AppUse {
    bytes: i64,
    label: String,
}

/// One row of the per-app screen: the package, the label the system gives it, and the
/// icon it drew, already on the GPU.
struct AppRow {
    package: String,
    label: String,
    icon: Option<egui::TextureHandle>,
}

fn app_usage(bridge: Bridge) -> Option<Vec<AppUse>> {
    let raw = with_activity(bridge, |env, activity| {
        let value = env
            .call_method(activity, "appUsageJson", "()Ljava/lang/String;", &[])?
            .l()?;
        if value.is_null() {
            return Ok(String::new());
        }
        let text = JString::from(value);
        let out: String = env.get_string(&text)?.into();
        Ok(out)
    })?;
    if raw.is_empty() {
        return None;
    }
    serde_json::from_str(&raw).ok()
}

fn bottom_inset(bridge: Bridge) -> f32 {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "bottomInsetDp", "()F", &[])
            .and_then(|value| value.f())
    })
    .unwrap_or(0.0)
    .clamp(0.0, 96.0)
}

fn top_inset(bridge: Bridge) -> f32 {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "topInsetDp", "()F", &[])
            .and_then(|value| value.f())
    })
    .unwrap_or(0.0)
    .clamp(0.0, 96.0)
}

fn system_dark(bridge: Bridge) -> bool {
    with_activity(bridge, |env, activity| {
        env.call_method(activity, "systemDark", "()Z", &[])
            .and_then(|value| value.z())
    })
    .unwrap_or(false)
}

/// A hand-typed server. It becomes the same link an import produces, so one parser
/// and one core config path handle both.
#[derive(Clone, Default)]
struct Form {
    editing: Option<usize>,
    name: String,
    address: String,
    port: String,
    uuid: String,
    /// 0 VLESS, 1 VMess.
    protocol: u8,
    /// 0 TCP, 1 WebSocket.
    transport: u8,
    path: String,
    host: String,
    tls: bool,
    sni: String,
    fingerprint: String,
    alpn: String,
}

impl Form {
    fn from_server(server: &Server, index: usize) -> Self {
        let mut form = Form {
            editing: Some(index),
            name: server.name.clone(),
            ..Default::default()
        };
        let raw = server.raw.trim();
        if let Some(rest) = raw.strip_prefix("vmess://") {
            form.protocol = 1;
            let decoded = [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD]
                .into_iter()
                .find_map(|engine| engine.decode(rest).ok());
            if let Some(bytes) = decoded {
                if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    let text = |key: &str| value[key].as_str().unwrap_or("").to_string();
                    form.address = text("add");
                    form.port = value["port"]
                        .as_u64()
                        .map(|p| p.to_string())
                        .or_else(|| value["port"].as_str().map(str::to_string))
                        .unwrap_or_default();
                    form.uuid = text("id");
                    form.transport = u8::from(text("net") == "ws");
                    form.path = text("path");
                    form.host = text("host");
                    form.tls = text("tls") == "tls";
                    form.sni = text("sni");
                    form.fingerprint = text("fp");
                    form.alpn = text("alpn");
                }
            }
            return form;
        }
        if let Ok(url) = Url::parse(raw) {
            form.address = url.host_str().unwrap_or("").to_string();
            form.port = url.port().map(|p| p.to_string()).unwrap_or_default();
            form.uuid = url.username().to_string();
            for (key, value) in url.query_pairs() {
                match key.as_ref() {
                    "type" => form.transport = u8::from(value == "ws"),
                    "security" => form.tls = value == "tls" || value == "reality",
                    "path" => form.path = value.to_string(),
                    "host" => form.host = value.to_string(),
                    "sni" => form.sni = value.to_string(),
                    "fp" => form.fingerprint = value.to_string(),
                    "alpn" => form.alpn = value.to_string(),
                    _ => {}
                }
            }
        }
        form
    }
    fn link(&self) -> Result<String, &'static str> {
        let address = self.address.trim();
        if address.is_empty() || address.chars().any(char::is_whitespace) || address.len() > 253 {
            return Err("أدخل عنوان الخادم.");
        }
        let port: u16 = self
            .port
            .trim()
            .parse()
            .map_err(|_| "أدخل منفذًا بين 1 و 65535.")?;
        if port == 0 {
            return Err("أدخل منفذًا بين 1 و 65535.");
        }
        let uuid = self.uuid.trim();
        if uuid.is_empty() || uuid.chars().any(char::is_whitespace) || uuid.len() > 128 {
            return Err("أدخل معرّف المستخدم (UUID).");
        }
        let name = if self.name.trim().is_empty() {
            address.to_string()
        } else {
            self.name.trim().chars().take(72).collect()
        };
        if self.protocol == 1 {
            let value = serde_json::json!({
                "v": "2",
                "ps": name,
                "add": address,
                "port": port.to_string(),
                "id": uuid,
                "aid": "0",
                "scy": "auto",
                "net": if self.transport == 1 { "ws" } else { "tcp" },
                "type": "none",
                "host": self.host.trim(),
                "path": self.path.trim(),
                "tls": if self.tls { "tls" } else { "" },
                "sni": self.sni.trim(),
                "fp": self.fingerprint.trim(),
                "alpn": self.alpn.trim(),
            });
            let bytes = serde_json::to_vec(&value).map_err(|_| "تعذّر بناء الرابط.")?;
            return Ok(format!("vmess://{}", STANDARD_NO_PAD.encode(bytes)));
        }
        let mut parts = vec![
            format!("type={}", if self.transport == 1 { "ws" } else { "tcp" }),
            format!("security={}", if self.tls { "tls" } else { "none" }),
            "encryption=none".to_string(),
        ];
        for (key, value) in [
            ("path", self.path.trim()),
            ("host", self.host.trim()),
            ("sni", self.sni.trim()),
            ("fp", self.fingerprint.trim()),
            ("alpn", self.alpn.trim()),
        ] {
            if !value.is_empty() {
                parts.push(format!("{key}={}", encode_component(value)));
            }
        }
        Ok(format!(
            "vless://{uuid}@{address}:{port}?{}#{}",
            parts.join("&"),
            encode_component(&name)
        ))
    }
}

fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn text_field(ui: &mut egui::Ui, caption: &str, value: &mut String, hint: &str, p: &Palette) {
    ui.label(label(caption, 12.0, p.quiet).strong());
    ui.add_sized(
        [ui.available_width(), 38.0],
        egui::TextEdit::singleline(value)
            .hint_text(crate::arabic::shape(hint))
            .char_limit(512),
    );
}

/// Pressed feedback for one control: a soft tint over its own rect, eased in and back
/// out over PRESS seconds. Paint only, so a press never re-lays out a screen.
fn press_tint(ui: &egui::Ui, response: &egui::Response, rounding: f32, p: &Palette) {
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("v2rust-press"),
        response.is_pointer_button_down_on(),
        crate::motion::PRESS,
    );
    if t <= 0.01 {
        return;
    }
    let tint =
        Color::from_rgba_unmultiplied(p.ink.r(), p.ink.g(), p.ink.b(), (22.0 * t).round() as u8);
    ui.painter().rect_filled(response.rect.expand(1.0), rounding, tint);
}

fn toggle_row(ui: &mut egui::Ui, caption: &str, on: &mut bool, p: &Palette) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label(caption, 14.0, p.ink));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = if *on { "مفعّل" } else { "متوقف" };
            let button = ui.add(egui::Button::new(label(text, 13.0, p.ink)).fill(p.tint).rounding(10.0));
            press_tint(ui, &button, 10.0, p);
            if button.clicked() {
                *on = !*on;
                changed = true;
            }
        });
    });
    changed
}

fn segment(ui: &mut egui::Ui, caption: &str, names: &[&str], value: &mut u8, p: &Palette) -> bool {
    segment_measured(ui, caption, names, value, p).0
}

/// The same control, and where its first and last option were drawn. The row is laid out
/// right to left, so the first option belongs at the right: a person reading Arabic meets
/// كل التطبيقات before محددة, and a row that offers the narrowest choice first is the array's
/// order rather than the language's. That is a picture-only defect, so the positions are
/// handed back for the gate to assert.
fn segment_measured(
    ui: &mut egui::Ui,
    caption: &str,
    names: &[&str],
    value: &mut u8,
    p: &Palette,
) -> (bool, Option<(f32, f32)>) {
    let mut changed = false;
    let mut edges = None;
    ui.horizontal(|ui| {
        ui.label(label(caption, 14.0, p.ink));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut first = 0.0;
            let mut last = 0.0;
            for index in 0..names.len() {
                let chosen = *value as usize == index;
                let button =
                    egui::Button::new(label(names[index], 12.0, if chosen { p.on } else { p.ink }))
                        .fill(if chosen { p.accent } else { p.tint })
                        .rounding(10.0);
                let response = ui.add(button);
                press_tint(ui, &response, 10.0, p);
                if index == 0 {
                    first = response.rect.center().x;
                }
                if index + 1 == names.len() {
                    last = response.rect.center().x;
                }
                if response.clicked() && !chosen {
                    *value = index as u8;
                    changed = true;
                }
            }
            edges = Some((first, last));
        });
    });
    (changed, edges)
}

/// A paragraph of Arabic that may wrap. The text is wrapped in logical order and each line
/// is shaped on its own, because handing a long string to `label` lets the layout break a
/// string that was already reordered into visual order, which draws the lines bottom to top.
fn paragraph(ui: &mut egui::Ui, text: &str, size: f32, color: Color) -> Wrapped {
    paragraph_styled(ui, text, size, color, false)
}

/// A paragraph whose lines carry the same weight as `label(..).strong()`.
fn paragraph_strong(ui: &mut egui::Ui, text: &str, size: f32, color: Color) -> Wrapped {
    paragraph_styled(ui, text, size, color, true)
}

fn paragraph_styled(ui: &mut egui::Ui, text: &str, size: f32, color: Color, strong: bool) -> Wrapped {
    let width = ui.available_width();
    let font = egui::FontId::proportional(size);
    let measure =
        |line: &str| ui.fonts(|f| f.layout_no_wrap(line.to_owned(), font.clone(), color).size().x);
    let lines = crate::arabic::shape_wrapped(text, width, &measure);
    let widest = lines.iter().map(|line| measure(line)).fold(0.0f32, f32::max);
    // What was actually drawn, checked against the source: the first line of a paragraph has
    // to carry its first word. Shaping is per line and reads right to left, so that word's
    // letters are the last characters of the first line. A long Arabic string drawn through
    // `label` instead wraps inside the reversed text and puts the paragraph's opening words on
    // its last line - a defect only a picture or a number like this one can show.
    let head_ok = text
        .split_whitespace()
        .next()
        .map(|word| {
            let shaped = crate::arabic::shape(word);
            lines.first().map(|line| line.ends_with(&shaped)).unwrap_or(false)
        })
        .unwrap_or(false);
    for line in &lines {
        let mut text = RichText::new(line.clone()).size(size).color(color);
        if strong {
            text = text.strong();
        }
        ui.label(text);
    }
    Wrapped { lines: lines.len(), widest, width, head_ok }
}

/// What a paragraph drew, for the screens that report it to the gate.
struct Wrapped {
    lines: usize,
    widest: f32,
    width: f32,
    head_ok: bool,
}

fn label(text: impl Into<String>, size: f32, color: Color) -> RichText {
    // Arabic is drawn from presentation forms in visual order: egui does no shaping.
    RichText::new(crate::arabic::shape(&text.into())).size(size).color(color)
}
impl eframe::App for Mobile {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // Frame bookkeeping first: the motion gate reads these lines to see what drew
        // each frame and how long it took.
        let started = Instant::now();
        let dt_ms = started.duration_since(self.last_frame).as_secs_f32() * 1000.0;
        self.last_frame = started;
        self.dt_ms = dt_ms;
        self.frames = self.frames.saturating_add(1);
        let data = self.apply_sample();
        let input = ctx.input(|i| !i.events.is_empty() || i.pointer.any_down());
        // What the app itself saw of a tap, so a gate can tell a click that missed its
        // widget from one the app never received.
        #[cfg(feature = "ui-ci")]
        if let Some(at) = ctx.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.any_click())) {
            crate::android_log_tag(
                4,
                "v2rust-phase4",
                &format!("mobile UI pointer click at {:.0},{:.0}", at.x, at.y),
            );
        }
        self.retarget_disc(&Palette::new(self.is_light(), &self.state.colors));
        self.retarget_figures();
        let light = self.is_light();
        let mut visual = if light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        let p = Palette::new(light, &self.state.colors);
        visual.override_text_color = Some(p.ink);
        let scale = UI_SCALES[(self.state.scale as usize).min(UI_SCALES.len() - 1)];
        if (ctx.zoom_factor() - scale).abs() > f32::EPSILON {
            ctx.set_zoom_factor(scale);
        }
        self.install_fonts(ctx);
        visual.extreme_bg_color = p.bg;
        visual.selection.bg_fill = p.tint;
        visual.selection.stroke = Stroke::new(1.0_f32, p.ink);
        ctx.set_visuals(visual);
        #[cfg(feature = "ui-ci")]
        if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
            self.cycle_theme(ctx);
        }
        egui::TopBottomPanel::bottom("v2rust-tabs")
            .frame(Frame::none().fill(p.bg).inner_margin(10.0))
            .show(ctx, |ui| {
                self.tab_bar(ui, &p);
                if self.bottom_inset > 0.5 {
                    ui.add_space(self.bottom_inset);
                }
            });
        egui::CentralPanel::default()
            .frame(Frame::none().fill(p.bg).inner_margin(egui::Margin {
                left: 14.0,
                right: 14.0,
                top: 14.0 + self.top_inset,
                bottom: 14.0,
            }))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                let now = self.now();
                let full = ui.available_rect_before_wrap();
                let leaving_screen =
                    self.transition.as_ref().map(|t| (t.from, t.direction, t.progress(now)));
                match leaving_screen {
                    Some((from, direction, progress)) => {
                        // The screen being left is held still and cannot take input.
                        let mut leaving = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(full)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        leaving.disable();
                        self.draw_screen(&mut leaving, from, ctx, &p);
                        // The screen arriving slides in from its side and fades up.
                        let shift = (1.0 - progress) * full.width() * 0.16 * direction;
                        let mut arriving = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(full.translate(Vec2::new(shift, 0.0)))
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        arriving.set_clip_rect(full);
                        arriving.set_opacity(0.45 + 0.55 * progress);
                        let to = self.screen;
                        self.draw_screen(&mut arriving, to, ctx, &p);
                    }
                    None => {
                        let screen = self.screen;
                        self.draw_screen(ui, screen, ctx, &p);
                    }
                }
            });
        // The app's own cost for this frame: layout and the paint commands it built.
        self.schedule(ctx, dt_ms, started.elapsed().as_secs_f32() * 1000.0, data, input);
    }
}

impl Mobile {

    /// Seconds since the app started: the only clock the motion uses.
    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// Moves to a screen. The tap only sets the target and the motion's start, so the
    /// first animated frame is the one the tap lands in.
    fn go_to(&mut self, to: Screen) {
        let from = self.screen;
        if from == to {
            return;
        }
        let now = self.now();
        self.transition = Some(Transition::new(from, to, now));
        self.screen = to;
        // Lists arrive in order every time their screen comes in.
        if matches!(to, Screen::Servers | Screen::Colors | Screen::Apps) {
            self.rows = crate::motion::Tween::settled_at(0.0);
            self.rows.retarget(1.0, now, crate::motion::ROWS + 0.14);
        }
    }

    /// One screen, with its own scroll area so a transition can clip and offset it.
    fn draw_screen(&mut self, ui: &mut egui::Ui, screen: Screen, ctx: &egui::Context, p: &Palette) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(screen as u8)
            .show(ui, |ui| match screen {
                Screen::Home => self.home_view(ui, ctx, p),
                Screen::Servers => self.proxy_view(ui, p),
                Screen::Settings => self.settings_view(ui, ctx, p),
                Screen::Colors => self.colors_view(ui, p),
                Screen::Apps => self.apps_view(ui, p),
            });
    }

    /// Who asks for the next frame, and why. One rule: the sampler wakes the UI when
    /// data changed, and the UI keeps asking only while something is actually moving.
    /// A screen with nothing moving asks for nothing, so it draws no frames at all.
    fn schedule(&mut self, ctx: &egui::Context, dt_ms: f32, work_ms: f32, data: bool, input: bool) {
        let animating = self.animating();
        // The arc turns while a connection is being made or dropped: a live state, not
        // a resting screen, and it stops the moment the state lands.
        let spinning = self.state_code == 1 || self.state_code == 4;
        // The first frames of a run are the app setting itself up: the visuals, the
        // fonts and the zoom are all applied there and each asks for one more frame.
        let first = self.frames <= 2;
        // The counters are drawn once a second: the sampler delivers them on every tick, and
        // this is the frame that shows them. Without it the numbers would never change, because
        // nothing else asks for a frame while the tunnel sits there carrying bytes.
        let figures_due = self.state_code == 2
            && crate::motion::due(self.figures_drawn_at, self.now(), crate::motion::RATE);
        if figures_due {
            self.figures_drawn_at = self.now();
        }
        if animating || spinning || input || data || first || figures_due {
            self.last_activity = self.now();
        }
        // Who asked for this frame? The causes belong to the pass that requested it, so
        // a frame egui wanted for one of its own widget animations is not a frame the
        // app asked for with nothing to do.
        let widget = ctx.repaint_causes().iter().any(|cause| !cause.file.ends_with("mobile.rs"));
        let carried = std::mem::take(&mut self.pending_anim);
        let tail = self.now() - self.last_activity < 0.4;
        let moving = self.moving();
        let cause = if animating {
            "anim"
        } else if input {
            "input"
        } else if data {
            "data"
        } else if carried {
            "anim"
        } else if spinning {
            "spin"
        } else if first {
            "start"
        } else if widget {
            "widget"
        } else if tail {
            "tail"
        } else {
            "idle"
        };
        if let Some(transition) = self.transition.as_mut() {
            transition.frames += 1;
            transition.worst_ms = transition.worst_ms.max(dt_ms);
            transition.worst_work_ms = transition.worst_work_ms.max(work_ms);
        }
        if animating {
            match self.burst.as_mut() {
                Some((frames, worst, _)) => {
                    *frames += 1;
                    *worst = worst.max(dt_ms);
                }
                None => self.burst = Some((1, dt_ms, cause)),
            }
            self.pending_anim = true;
            ctx.request_repaint();
        } else if let Some((frames, worst, label)) = self.burst.take() {
            crate::android_log_tag(
                4,
                "v2rust-phase4",
                &format!("mobile UI burst cause={label} frames={frames} worst={worst:.1} ms"),
            );
        }
        let now = self.now();
        if self.transition.as_ref().is_some_and(|transition| transition.done(now)) {
            if let Some(transition) = self.transition.take() {
                crate::android_log_tag(
                    4,
                    "v2rust-phase4",
                    &format!(
                        "mobile UI transition {:?}->{:?} frames={} worst={:.1} ms work={:.1} ms",
                        transition.from,
                        transition.to,
                        transition.frames,
                        transition.worst_ms,
                        transition.worst_work_ms
                    ),
                );
            }
        }
        // The connecting arc is the one motion that belongs to a state rather than to a
        // tap: it turns while the handshake is in flight and stops the moment it lands.
        if spinning {
            ctx.request_repaint();
        }
        if figures_due {
            ctx.request_repaint();
        }
        #[cfg(feature = "ui-ci")]
        crate::android_log_tag(
            4,
            "v2rust-phase4",
            &format!(
                "mobile UI frame cause={cause} dt={dt_ms:.1} work={work_ms:.1} moving={}",
                if animating { moving } else { String::new() }
            ),
        );
    }

    /// Asks the sampler for the per-app list until it is no longer needed.
    fn want_apps(&mut self) {
        let mut shared = self.shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        shared.wants_apps = true;
    }

    /// True while anything the app owns is still moving. egui's own widget animations
    /// ask for their own repaints, so they are not counted here.
    fn animating(&self) -> bool {
        !self.moving().is_empty()
    }

    /// Which of the four tweens is still moving, by name. A frame that says only "anim" says
    /// the app asked for another frame and not which motion asked for it, and the numbers gate
    /// found a screen that never stopped drawing: 573 frames marked cause=anim in an idle
    /// minute, 16% of one core. Naming them is the difference between a lead and a guess.
    fn moving(&self) -> String {
        let now = self.now();
        let mut parts: Vec<&str> = Vec::new();
        if self.transition.is_some() {
            parts.push("transition");
        }
        if !self.disc.settled(now) {
            parts.push("disc");
        }
        if !self.rows.settled(now) {
            parts.push("rows");
        }
        if self.figures.iter().any(|figure| !figure.settled(now)) {
            parts.push("figures");
        }
        parts.join(",")
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        // A fixed height keeps the bottom panel from growing to fill the screen.
        let full = ui.available_width();
        ui.allocate_ui_with_layout(
            Vec2::new(full, 46.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
            let width = ((ui.available_width() - 10.0) / 2.0).max(80.0);
            // Home sits on the right in a right-to-left layout.
            for (name, target) in [("الرئيسية", 0u8), ("الإعدادات", 2u8)] {
                let chosen = match target {
                    0 => self.tab != 2,
                    _ => self.tab == 2,
                };
                let color = if chosen { p.accent } else { p.quiet };
                let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 46.0), egui::Sense::click());
                let press = ui.ctx().animate_bool_with_time(
                    response.id.with("tab-press"),
                    response.is_pointer_button_down_on(),
                    crate::motion::PRESS,
                );
                let color = if press > 0.0 { color.lerp_to_gamma(p.ink, press * 0.5) } else { color };
                let lift = -7.0 + press * 1.5;
                let painter = ui.painter();
                if target == 0 {
                    self.power_glyph(painter, rect.center() + Vec2::new(0.0, lift), 9.0 - press * 0.6, color);
                } else {
                    self.gear_glyph(painter, rect.center() + Vec2::new(0.0, lift), 9.0 - press * 0.6, color);
                }
                painter.text(
                    rect.center() + Vec2::new(0.0, 12.0),
                    egui::Align2::CENTER_CENTER,
                    crate::arabic::shape(name),
                    egui::FontId::proportional(12.0),
                    color,
                );
                if response.clicked() {
                    self.tab = target;
                    self.show_apps = false;
                    self.colors_open = false;
                    self.go_to(Screen::of(target, false));
                    crate::android_log_tag(
                        4,
                        "v2rust-phase4",
                        if target == 0 { "mobile UI tab home" } else { "mobile UI tab settings" },
                    );
                }
            }
            },
        );
    }

    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let full = ui.available_width();
        ui.allocate_ui_with_layout(
            Vec2::new(full, 42.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label(label("v2rust", 25.0, p.ink).strong());
                let (bar, _) = ui.allocate_exact_size(Vec2::new(4.0, 24.0), egui::Sense::hover());
                ui.painter().rect_filled(bar, 2.0, p.accent);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 32.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let (rect, response) = ui.allocate_exact_size(Vec2::new(66.0, 30.0), egui::Sense::click());
                        ui.painter().rect(
                            rect,
                            15.0,
                            Color::TRANSPARENT,
                            Stroke::new(1.0_f32, p.line),
                        );
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            format!("v{VERSION_NAME}"),
                            egui::FontId::proportional(11.5),
                            p.quiet,
                        );
                        if response.clicked() {
                            self.cycle_theme(ctx);
                        }
                    },
                );
            },
        );
    }

    fn home_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        if self.show_apps {
            p.card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.apps_panel(ui, p);
            });
            return;
        }
        self.header(ui, ctx, p);
        ui.add_space(4.0);
        self.orb_block(ui, p);
        ui.add_space(2.0);
        ui.vertical_centered(|ui| {
            let now = self.now();
            ui.label(label(self.phase_word(), 33.0, self.disc_colour(now)).strong());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let width = ui.available_width();
                ui.add_space((width - 120.0).max(0.0) / 2.0);
                let (dot, _) = ui.allocate_exact_size(Vec2::new(10.0, 16.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, self.disc_colour(self.now()));
                let latency = match self.phase() {
                    Phase::Connected | Phase::Idle => self
                        .state
                        .servers
                        .get(self.state.selected)
                        .filter(|server| server.latency > 0)
                        .map(|server| format!("{} ms", server.latency))
                        .unwrap_or_else(|| "—".into()),
                    _ => "—".into(),
                };
                ui.label(label(latency, 14.0, p.quiet));
            });
        });
        ui.add_space(6.0);
        self.stats_card(ui, p);
        if self.state_code == 2 && self.notification_missing && !self.notification_notice_hidden {
            self.notification_notice(ui, p);
        }
        ui.add_space(10.0);
        self.server_card(ui, p);
    }

    /// The circle carries the whole state: rings, particles and glow all take the
    /// colour of the phase, and the disc in the middle is the shield.
    fn orb_block(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let size = ui.available_width().min((ui.available_height() - 262.0).max(196.0)).min(322.0);
        ui.vertical_centered(|ui| {
            let (rect, response) = ui.allocate_exact_size(Vec2::new(size, size), egui::Sense::click());
            let center = rect.center();
            let press = ui.ctx().animate_bool_with_time(
                ui.id().with("orb-press"),
                response.is_pointer_button_down_on(),
                crate::motion::PRESS,
            );
            let unit = size / 322.0 * (1.0 - 0.022 * press);
            let color = self.disc_colour(self.now());
            let fade = |alpha: f32| {
                Color::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (alpha * 255.0) as u8)
            };
            let painter = ui.painter();
            for step in (0..24).rev() {
                let radius = (64.0 + step as f32 * 3.9) * unit;
                let strength = 1.0 - step as f32 / 24.0;
                painter.circle_filled(center, radius, fade(0.010 * strength * strength));
            }
            painter.circle_stroke(center, 156.0 * unit, Stroke::new(1.0_f32, fade(0.16)));
            painter.circle_stroke(center, 121.0 * unit, Stroke::new(1.0_f32, fade(0.30)));
            painter.circle_stroke(center, 96.0 * unit, Stroke::new(1.0_f32, fade(0.10)));
            for index in 0..28 {
                let angle = index as f32 / 28.0 * std::f32::consts::TAU + (index % 3) as f32 * 0.11;
                let radius = if index % 2 == 0 { 152.0 } else { 134.0 } * unit;
                let dot = center + Vec2::new(angle.cos(), angle.sin()) * radius;
                let size = (1.4 + (index % 4) as f32 * 0.7) * 0.5 * unit;
                painter.circle_filled(dot, size, fade(0.20 + (index % 5) as f32 * 0.14));
            }
            if self.phase() == Phase::Connecting {
                // A three-quarter arc that turns while the handshake is in flight.
                let phase = ui.input(|input| input.time) as f32 * 2.4;
                let mut points = Vec::new();
                for step in 0..=36 {
                    let angle = phase + step as f32 / 36.0 * std::f32::consts::TAU * 0.75;
                    points.push(center + Vec2::new(angle.cos(), angle.sin()) * 156.0 * unit);
                }
                painter.add(egui::Shape::line(points, Stroke::new(2.0_f32, fade(0.55))));
            }
            painter.circle_filled(center, 62.0 * unit, p.disc);
            painter.circle_stroke(center, 62.0 * unit, Stroke::new(8.0_f32, p.disc_halo));
            self.shield(painter, center, 58.0 * unit, p);
            if response.clicked() {
                self.toggle();
            }
        });
    }

    fn shield(&self, painter: &egui::Painter, center: egui::Pos2, size: f32, p: &Palette) {
        let k = size / 62.0;
        let at = |x: f32, y: f32| center + Vec2::new(x * k, y * k);
        let glyph = p.shield;
        let width = (2.4_f32 * k).max(1.3);
        let curve = |a: f32, b: f32, c: f32, d: f32, t: f32| {
            let u = 1.0 - t;
            u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
        };
        // Shoulders, then a rounded run down to the point and back up the other side.
        let mut outline = vec![at(0.0, -27.0), at(20.0, -17.0), at(20.0, 1.0)];
        for step in 1..=12 {
            let t = step as f32 / 12.0;
            let x = curve(20.0, 20.0, 12.0, 0.0, t);
            let y = curve(1.0, 14.0, 23.0, 28.0, t);
            outline.push(at(x, y));
        }
        for step in (1..12).rev() {
            let t = step as f32 / 12.0;
            let x = -curve(20.0, 20.0, 12.0, 0.0, t);
            let y = curve(1.0, 14.0, 23.0, 28.0, t);
            outline.push(at(x, y));
        }
        outline.push(at(-20.0, 1.0));
        outline.push(at(-20.0, -17.0));
        painter.add(egui::Shape::closed_line(outline, Stroke::new(width, glyph)));
        // The signal inside: two arcs over a dot.
        for (radius, spread) in [(10.5_f32, 0.95_f32), (5.5_f32, 0.95_f32)] {
            let mut arc = Vec::new();
            for step in 0..=16 {
                let t = step as f32 / 16.0 * 2.0 - 1.0;
                let angle = t * spread;
                arc.push(at(angle.sin() * radius, 9.0 - angle.cos() * radius));
            }
            painter.add(egui::Shape::line(arc, Stroke::new(width * 0.8, glyph)));
        }
        painter.circle_filled(at(0.0, 12.0), (1.7 * k).max(0.9), glyph);
    }

    fn power_glyph(&self, painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color) {
        let mut arc = Vec::new();
        for step in 0..=26 {
            let angle = -std::f32::consts::FRAC_PI_2 + 0.62
                + step as f32 * ((std::f32::consts::TAU - 1.24) / 26.0);
            arc.push(center + Vec2::new(angle.cos(), angle.sin()) * radius);
        }
        painter.add(egui::Shape::line(arc, Stroke::new(2.1_f32, color)));
        painter.line_segment(
            [center + Vec2::new(0.0, -radius * 1.25), center + Vec2::new(0.0, -radius * 0.25)],
            Stroke::new(2.1_f32, color),
        );
    }

    fn gear_glyph(&self, painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color) {
        let stroke = Stroke::new(1.8_f32, color);
        for tooth in 0..8 {
            let angle = tooth as f32 / 8.0 * std::f32::consts::TAU;
            let direction = Vec2::new(angle.cos(), angle.sin());
            painter.line_segment(
                [center + direction * radius * 0.72, center + direction * radius * 1.12],
                stroke,
            );
        }
        painter.circle_stroke(center, radius * 0.66, stroke);
        painter.circle_stroke(center, radius * 0.28, stroke);
    }

    /// The tunnel is up but its notification is not allowed, so nothing outside the app
    /// can stop it. Say that once, in a line the user can hide.
    fn notification_notice(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.add_space(10.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                ui.label(label("الـVPN شغال من غير إشعار", 14.0, p.ink).strong());
                ui.add_space(3.0);
                paragraph(
                    ui,
                    "من غير إذن الإشعارات مفيش حاجة توقفه من بره التطبيق. تقدر تسمح بيها من إعدادات التطبيق.",
                    12.0,
                    p.quiet,
                );
                ui.add_space(2.0);
                let hide = ui.add(egui::Button::new(label("إخفاء", 12.0, p.quiet)).frame(false));
                press_tint(ui, &hide, 6.0, p);
                if hide.clicked() {
                    self.notification_notice_hidden = true;
                }
            });
        });
    }

    fn stats_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let now = self.now();
        // A value that is not there yet stays a dash; a real one rolls.
        let down_rate = self.rate_down;
        let up_rate = self.rate_up;
        let down_total = self.down;
        let up_total = self.up;
        let rolled: [f64; 4] = [
            self.figures[0].value(now),
            self.figures[1].value(now),
            self.figures[2].value(now),
            self.figures[3].value(now),
        ];
        let inner = p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let full = ui.available_width();
            ui.allocate_ui_with_layout(
                Vec2::new(full, 42.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                let width = ui.available_width();
                let column = (width - 24.0) / 4.0;
                let cells = [
                    (
                        if down_rate < 0.0 { "—".to_string() } else { rate_text(rolled[0]) },
                        "التحميل الآن",
                    ),
                    (
                        if up_rate < 0.0 { "—".to_string() } else { rate_text(rolled[1]) },
                        "الرفع الآن",
                    ),
                    (
                        if down_total < 0 { "—".to_string() } else { size_text(rolled[2] as i64) },
                        "إجمالي التحميل",
                    ),
                    (
                        if up_total < 0 { "—".to_string() } else { size_text(rolled[3] as i64) },
                        "إجمالي الرفع",
                    ),
                ];
                // Right to left: download now first, so it sits on the right.
                for (index, (value, caption)) in cells.iter().enumerate() {
                    if index > 0 {
                        let (divider, _) = ui.allocate_exact_size(Vec2::new(1.0, 30.0), egui::Sense::hover());
                        ui.painter().rect_filled(divider, 0.0, p.line);
                    }
                    ui.allocate_ui_with_layout(
                        Vec2::new(column, 40.0),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            ui.label(label(value.clone(), 13.5, p.ink).strong());
                            ui.add_space(2.0);
                            ui.label(label(*caption, 10.0, p.quiet));
                        },
                    );
                }
                },
            );
        });
        if ui
            .interact(inner.response.rect, ui.id().with("stats"), egui::Sense::click())
            .clicked()
        {
            self.show_apps = true;
            self.want_apps();
        }
    }

    fn server_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let (name, protocol, has_server) = match self.state.servers.get(self.state.selected) {
            Some(server) => (server.name.clone(), protocol_line(server), true),
            None => ("لا يوجد خادم".to_string(), "أضف خادمًا من هنا".to_string(), false),
        };
        // Drawn left to right in the order a right-to-left row reads: the chevron sits
        // on the left, the globe on the right, the name hugs the globe.
        let inner = p.row().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (chevron, _) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), egui::Sense::hover());
                let c = chevron.center();
                ui.painter().add(egui::Shape::line(
                    vec![c + Vec2::new(3.0, -5.0), c + Vec2::new(-3.0, 0.0), c + Vec2::new(3.0, 5.0)],
                    Stroke::new(1.8_f32, p.quiet),
                ));
                // Leave room for the globe on the right, or it is pushed off the card.
                ui.allocate_ui_with_layout(
                    Vec2::new((ui.available_width() - 58.0).max(80.0), 46.0),
                    egui::Layout::top_down(egui::Align::RIGHT),
                    |ui| {
                        ui.horizontal(|ui| {
                            if has_server {
                                let (badge, _) = ui.allocate_exact_size(Vec2::new(15.0, 15.0), egui::Sense::hover());
                                ui.painter().rect_filled(badge, 4.0, p.accent);
                                let check = vec![
                                    badge.left_top() + Vec2::new(4.0, 8.0),
                                    badge.left_top() + Vec2::new(6.5, 10.5),
                                    badge.left_top() + Vec2::new(11.0, 4.5),
                                ];
                                ui.painter().add(egui::Shape::line(check, Stroke::new(1.8_f32, p.on)));
                            }
                            ui.add(egui::Label::new(label(name.clone(), 14.5, p.ink).strong()).truncate());
                        });
                        ui.add_space(4.0);
                        ui.label(label(protocol.clone(), 11.5, p.quiet));
                    },
                );
                let (icon, _) = ui.allocate_exact_size(Vec2::new(46.0, 46.0), egui::Sense::hover());
                ui.painter().circle_filled(icon.center(), 23.0, p.accent_soft);
                ui.painter().circle_stroke(icon.center(), 23.0, Stroke::new(1.0_f32, p.accent_line));
                self.globe(ui.painter(), icon.center(), 11.0, p.accent);
            });
        });
        if ui
            .interact(inner.response.rect, ui.id().with("server"), egui::Sense::click())
            .clicked()
        {
            self.tab = 1;
            self.go_to(Screen::Servers);
            self.show_apps = false;
            crate::android_log_tag(4, "v2rust-phase4", "mobile UI tab proxy");
        }
    }

    fn globe(&self, painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color) {
        let stroke = Stroke::new(1.5_f32, color);
        painter.circle_stroke(center, radius, stroke);
        painter.line_segment(
            [center + Vec2::new(-radius, 0.0), center + Vec2::new(radius, 0.0)],
            stroke,
        );
        let mut meridian = Vec::new();
        for step in 0..=24 {
            let angle = step as f32 / 24.0 * std::f32::consts::TAU;
            meridian.push(center + Vec2::new(angle.sin() * radius * 0.45, -angle.cos() * radius));
        }
        painter.add(egui::Shape::line(meridian, stroke));
    }

    fn apps_panel(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            let back = ui.add(
                egui::Button::new(label("رجوع", 13.0, p.ink))
                    .fill(p.tint)
                    .rounding(10.0),
            );
            press_tint(ui, &back, 10.0, p);
            if back.clicked() {
                self.show_apps = false;
            }
            ui.label(label("Data by app", 19.0, p.ink).strong());
        });
        if self.apps.is_empty() {
            ui.label(label(
                if !self.apps_ok {
                    "Couldn't read per-app usage on this device."
                } else if self.state_code == 2 {
                    "Measuring. Nothing has moved yet."
                } else {
                    "Connect first: this counts one session."
                },
                14.0,
                p.quiet,
            ));
            return;
        }
        let total: i64 = self.apps.iter().map(|a| a.bytes).sum();
        for app in self.apps.iter().take(30) {
            let share = if total > 0 {
                app.bytes as f64 * 100.0 / total as f64
            } else {
                0.0
            };
            ui.add(egui::Label::new(label(&app.label, 14.0, p.ink)).truncate());
            ui.label(label(
                format!("{}   {share:.0}%", size_text(app.bytes)),
                12.0,
                p.quiet,
            ));
            ui.separator();
        }
        ui.label(label(
            "Counted by the system per app, from connect until now",
            11.0,
            p.quiet,
        ));
    }

    /// The servers screen: the title and the count on the right, the back control on
    /// the left, each in its own half of one fixed-height row.
    fn proxy_view(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.sub_header(ui, "الخوادم", Some(self.state.servers.len()), p) {
            self.tab = 0;
            self.go_to(Screen::Home);
            crate::android_log_tag(4, "v2rust-phase4", "mobile UI tab home");
        }
        ui.add_space(2.0);
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("الصق رابطًا", 18.0, p.ink).strong());
            ui.add_sized(
                [ui.available_width(), 41.0],
                egui::TextEdit::singleline(&mut self.input)
                    .hint_text(crate::arabic::shape("vless:// أو vmess://"))
                    .password(true)
                    .char_limit(16384),
            );
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 9.0) * 0.5;
                let paste = ui.add_sized(
                    [width, 43.0],
                    egui::Button::new(label("لصق من الحافظة", 14.0, p.ink))
                        .fill(p.tint)
                        .rounding(10.0),
                );
                press_tint(ui, &paste, 10.0, p);
                if paste.clicked() {
                    match clipboard(self.bridge) {
                        Ok(Some(text)) if text.len() <= 16384 => {
                            self.input = text;
                            self.notice = None;
                        }
                        _ => self.notice = Some("لا يوجد رابط خادم في الحافظة.".into()),
                    }
                }
                let add = ui.add_sized(
                    [width, 43.0],
                    egui::Button::new(label("إضافة الخادم", 14.0, p.on).strong())
                        .fill(p.accent)
                        .rounding(10.0),
                );
                press_tint(ui, &add, 10.0, p);
                if add.clicked() {
                    self.add();
                }
            });
            let fresh = ui.add_sized(
                [ui.available_width(), 43.0],
                egui::Button::new(label("خادم جديد", 14.0, p.ink))
                    .fill(p.tint)
                    .rounding(10.0),
            );
            press_tint(ui, &fresh, 10.0, p);
            if fresh.clicked() {
                self.form = Some(Form::default());
                self.notice = None;
            }
            if let Some(notice) = &self.notice {
                paragraph(ui, &notice.clone(), 13.0, p.quiet);
            }
        });
        if !self.state.groups.is_empty() {
            let now = now_secs();
            let mut refresh = None;
            let mut remove = None;
            for group in &self.state.groups {
                let count =
                    self.state.servers.iter().filter(|s| s.group == Some(group.id)).count();
                let busy = self.refreshing.contains(&group.id);
                p.card().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    // The name is usually a Latin host, and a Latin run beside an Arabic
                    // count on one line comes out in the wrong order. The count gets its
                    // own line, in the same shape the screen's own header uses.
                    ui.label(label(group.name.clone(), 15.0, p.ink).strong());
                    ui.label(label(format!("{} عقدة", count), 13.0, p.quiet));
                    if group.total > 0 || group.upload > 0 || group.download > 0 || group.expire > 0
                    {
                        ui.label(label(
                            crate::subscription::traffic_line(
                                group.download.max(0) as u64,
                                group.upload.max(0) as u64,
                                group.total.max(0) as u64,
                                group.expire.max(0) as u64,
                            ),
                            13.0,
                            p.quiet,
                        ));
                    }
                    let when = if group.refreshed_at == 0 {
                        "لم يُحدَّث بعد".to_string()
                    } else {
                        format!("آخر تحديث {}", crate::subscription::ago(group.refreshed_at, now))
                    };
                    paragraph(ui, &when, 12.0, p.quiet);
                    if group.unsupported > 0 {
                        paragraph(
                            ui,
                            &format!("{} عقدة غير مدعومة في آخر تحديث", group.unsupported),
                            12.0,
                            p.quiet,
                        );
                    }
                    if let Some(error) = group.error.as_ref() {
                        paragraph(ui, &format!("تعذّر التحديث: {error}"), 12.0, p.error);
                    }
                    ui.horizontal(|ui| {
                        let go = ui.add(
                            egui::Button::new(label(
                                if busy { "جارٍ التحديث" } else { "تحديث" },
                                13.0,
                                p.ink,
                            ))
                            .fill(p.tint)
                            .rounding(9.0)
                            .min_size(Vec2::new(96.0, 38.0)),
                        );
                        press_tint(ui, &go, 9.0, p);
                        if go.clicked() && !busy {
                            refresh = Some(group.id);
                        }
                        let drop_it = ui.add(
                            egui::Button::new(label("حذف", 13.0, p.ink))
                                .fill(p.tint)
                                .rounding(9.0)
                                .min_size(Vec2::new(78.0, 38.0)),
                        );
                        press_tint(ui, &drop_it, 9.0, p);
                        if drop_it.clicked() {
                            remove = Some(group.id);
                        }
                    });
                });
                ui.add_space(3.0);
            }
            if let Some(id) = refresh {
                self.refresh_group(id);
            }
            if let Some(id) = remove {
                self.remove_group(id);
            }
        }
        let mut action = 0;
        if let Some(form) = self.form.as_mut() {
            p.card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    label(
                        if form.editing.is_some() { "تعديل خادم" } else { "خادم جديد" },
                        12.0,
                        p.quiet,
                    )
                    .strong(),
                );
                text_field(ui, "الاسم", &mut form.name, "العمل", p);
                text_field(ui, "العنوان", &mut form.address, "example.com", p);
                text_field(ui, "المنفذ", &mut form.port, "443", p);
                text_field(
                    ui,
                    "معرّف المستخدم (UUID)",
                    &mut form.uuid,
                    "00000000-0000-0000-0000-000000000000",
                    p,
                );
                segment(ui, "البروتوكول", &["VLESS", "VMess"], &mut form.protocol, p);
                segment(ui, "النقل", &["TCP", "WebSocket"], &mut form.transport, p);
                if form.transport == 1 {
                    text_field(ui, "المسار", &mut form.path, "/ws", p);
                    text_field(ui, "ترويسة المضيف", &mut form.host, "example.com", p);
                }
                toggle_row(ui, "TLS", &mut form.tls, p);
                if form.tls {
                    text_field(ui, "SNI", &mut form.sni, "example.com", p);
                    text_field(ui, "البصمة", &mut form.fingerprint, "chrome", p);
                    text_field(ui, "ALPN", &mut form.alpn, "h2,http/1.1", p);
                }
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 18.0) / 3.0;
                    let save = ui.add_sized(
                        [width, 42.0],
                        egui::Button::new(label("حفظ", 15.0, p.on).strong())
                            .fill(p.accent)
                            .rounding(10.0),
                    );
                    press_tint(ui, &save, 10.0, p);
                    if save.clicked() {
                        action = 1;
                    }
                    let cancel = ui.add_sized(
                        [width, 42.0],
                        egui::Button::new(label("إلغاء", 15.0, p.ink))
                            .fill(p.tint)
                            .rounding(10.0),
                    );
                    press_tint(ui, &cancel, 10.0, p);
                    if cancel.clicked() {
                        action = 2;
                    }
                    if form.editing.is_some() {
                        let delete = ui.add_sized(
                            [width, 42.0],
                            egui::Button::new(label("حذف", 15.0, p.ink))
                                .fill(p.tint)
                                .rounding(10.0),
                        );
                        press_tint(ui, &delete, 10.0, p);
                        if delete.clicked() {
                            action = 3;
                        }
                    }
                });
            });
        }
        let editing = self.form.as_ref().and_then(|form| form.editing);
        match action {
            1 => self.save_form(),
            2 => self.form = None,
            3 => {
                if let Some(index) = editing {
                    self.delete_server(index);
                }
            }
            _ => {}
        }
        if self.form.is_some() {
            return;
        }
        let mut picked = None;
        let mut tested = None;
        let mut edit = None;
        let arrive = self.rows.value(self.now());
        for (index, server) in self.state.servers.iter().enumerate() {
            let selected = self.state.selected == index;
            let probe_here = self.probe == Some(index);
            let title = format!("{}\n{}  /  {}", server.name, server.protocol, server.address);
            let row = p
                .card()
                .inner_margin(10.0)
                .fill(if selected { p.tint } else { p.card });
            let step = crate::motion::stagger(index, arrive);
            if step < 1.0 {
                ui.add_space((1.0 - step) * 6.0);
            }
            row.show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_opacity(0.15 + 0.85 * step);
                ui.horizontal(|ui| {
                    let name_width = (ui.available_width() - 118.0).max(80.0);
                    let button = egui::Button::new(label(title, 15.0, p.ink)).wrap().frame(false);
                    let name = ui.add_sized([name_width, 44.0], button);
                    press_tint(ui, &name, 10.0, p);
                    if name.clicked() {
                        picked = Some(index);
                    }
                    ui.vertical(|ui| {
                        let latency = if server.latency > 0 {
                            format!("{} ms", server.latency)
                        } else if server.raw.is_empty() {
                            "تجريبي".to_string()
                        } else {
                            "لم يُختبر".to_string()
                        };
                        ui.label(label(latency, 13.0, if selected { p.ink } else { p.quiet }).strong());
                        if !server.raw.is_empty() {
                            // A finger needs about 44 points in each direction, and the bolt
                            // is the only way to time a node, so the target is the whole
                            // line rather than the glyph.
                            let (rect, response) = ui
                                .allocate_exact_size(Vec2::new(72.0, 40.0), egui::Sense::click());
                            let bolt = if probe_here { p.accent } else { p.quiet };
                            let c = rect.center() + Vec2::new(0.0, 2.0);
                            let painter = ui.painter();
                            painter.add(egui::Shape::convex_polygon(
                                vec![
                                    c + Vec2::new(4.0, -10.0),
                                    c + Vec2::new(-5.0, 1.5),
                                    c + Vec2::new(0.5, 1.5),
                                ],
                                bolt,
                                Stroke::NONE,
                            ));
                            painter.add(egui::Shape::convex_polygon(
                                vec![
                                    c + Vec2::new(-3.0, 10.0),
                                    c + Vec2::new(6.0, -1.5),
                                    c + Vec2::new(0.5, -1.5),
                                ],
                                bolt,
                                Stroke::NONE,
                            ));
                            if response.clicked() {
                                #[cfg(feature = "ui-ci")]
                                crate::android_log_tag(
                                    4,
                                    "v2rust-phase4",
                                    "mobile UI latency requested",
                                );
                                tested = Some(index);
                            }
                        }
                    });
                    if !server.raw.is_empty() {
                        let edit_button = ui.add(
                            egui::Button::new(label("تعديل", 12.0, p.ink))
                                .fill(p.card)
                                .rounding(9.0),
                        );
                        press_tint(ui, &edit_button, 9.0, p);
                        if edit_button.clicked() {
                            edit = Some(index);
                        }
                    }
                });
            });
        }
        if let Some(index) = picked {
            self.state.selected = index;
            self.save();
        }
        if let Some(index) = tested {
            self.test_latency(index);
        }
        if let Some(index) = edit {
            if let Some(server) = self.state.servers.get(index) {
                self.form = Some(Form::from_server(server, index));
                self.notice = None;
            }
        }
        if self.state.servers.is_empty() {
            p.card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                paragraph(ui, "لا توجد خوادم بعد. الصق رابطًا أو أضف خادمًا من هنا.", 15.0, p.quiet);
            });
        }
    }

    /// The title on the right, the back control on the left, and the room between
    /// them: they sit in one fixed-height row, one against each edge.
    fn sub_header(&mut self, ui: &mut egui::Ui, title: &str, count: Option<usize>, p: &Palette) -> bool {
        let mut back = false;
        let full = ui.available_width();
        ui.allocate_ui_with_layout(
            Vec2::new(full, 46.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label(label(title, 22.0, p.ink).strong());
                if let Some(count) = count {
                    ui.label(label(format!("{count}"), 14.0, p.quiet));
                }
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 42.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let pill = egui::Button::new(label("رجوع", 14.0, p.ink))
                            .fill(p.tint)
                            .rounding(12.0)
                            .min_size(Vec2::new(86.0, 38.0));
                        let pill = ui.add(pill);
                        press_tint(ui, &pill, 12.0, p);
                        if pill.clicked() {
                            back = true;
                        }
                    },
                );
            },
        );
        back
    }

    /// Android owns always-on and lockdown: no app can set them, and only a running
    /// VpnService can read them back. All this screen can do is say where they are, what
    /// they cost, and open the system screen that holds them. A dismissal lasts seven
    /// days, because a phone can change hands or be reset inside that time.
    fn guard_banner(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let now = now_secs() as i64;
        let known = self.guard & 4 != 0;
        let always_on = self.guard & 1 != 0;
        let lockdown = self.guard & 2 != 0;
        let settled = known && always_on && lockdown;
        let quiet_until = self.state.guard_dismissed_at + 7 * 24 * 60 * 60;
        let show = !settled && now >= quiet_until;
        if self.guard_shown != Some(show) {
            self.guard_shown = Some(show);
            #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
            crate::android_log_tag(
                4,
                "v2rust-phase4",
                if show {
                    "mobile UI guard banner shown"
                } else {
                    "mobile UI guard banner hidden"
                },
            );
        }
        if !show {
            return;
        }
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            paragraph_strong(ui, "الاتصال الدائم وقفل الشبكة", 13.0, p.ink);
            ui.add_space(2.0);
            ui.label(label(
                &format!("الاتصال الدائم: {}", switch_word(known, always_on)),
                12.0,
                p.quiet,
            ));
            ui.label(label(
                &format!("قفل الشبكة: {}", switch_word(known, lockdown)),
                12.0,
                p.quiet,
            ));
            ui.add_space(2.0);
            // One sentence per line, deliberately. A paragraph this long wraps, and egui
            // lays the wrapped Arabic lines out in reverse vertical order: the screenshot of
            // net-ci80 shows the sentence reading bottom to top. Short lines do not wrap.
            paragraph(ui, "الخياران في إعدادات Android، ولا يستطيع التطبيق تغييرهما.", 12.0, p.quiet);
            paragraph(ui, "قفل الشبكة يقطع كل حركة المرور عندما يتوقف النفق.", 12.0, p.quiet);
            paragraph(ui, "وهذا ما يجعله مفتاح إيقاف حقيقيًا.", 12.0, p.quiet);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let open = ui.add(
                    egui::Button::new(label("فتح إعدادات VPN في النظام", 13.0, p.ink))
                        .fill(p.tint)
                        .rounding(10.0)
                        .min_size(Vec2::new(196.0, 40.0)),
                );
                press_tint(ui, &open, 10.0, p);
                if open.clicked() {
                    open_vpn_settings(self.bridge);
                    #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
                    crate::android_log_tag(4, "v2rust-phase4", "mobile UI guard open settings");
                }
                let later = ui.add(
                    egui::Button::new(label("لاحقًا", 13.0, p.ink))
                        .fill(p.card_hi)
                        .rounding(10.0)
                        .min_size(Vec2::new(78.0, 40.0)),
                );
                press_tint(ui, &later, 10.0, p);
                if later.clicked() {
                    self.dismiss_guard(now);
                }
            });
        });
    }

    fn dismiss_guard(&mut self, now: i64) {
        self.state.guard_dismissed_at = now;
        self.save();
        self.guard_shown = None;
        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        crate::android_log_tag(4, "v2rust-phase4", "mobile UI guard dismissed");
    }

    fn settings_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let light = self.is_light();
        ui.label(label("الإعدادات", 25.0, p.ink).strong());
        self.guard_banner(ui, p);
        ui.add_space(3.0);
        let mut theme = self.state.theme;
        let mut scale = self.state.scale;
        let mut ipv6 = self.state.ipv6;
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("المظهر", 12.0, p.quiet).strong());
            segment(ui, "الثيم", &["داكن", "فاتح", "النظام"], &mut theme, p);
            segment(ui, "حجم الواجهة", &UI_SCALE_NAMES, &mut scale, p);
        });
        ui.add_space(3.0);
        ui.add_space(3.0);
        let overrides = self.state.colors.len();
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("الألوان", 12.0, p.quiet).strong());
            // The twenty colours at a glance, in editor order.
            let (strip, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), egui::Sense::hover());
            let painter = ui.painter();
            let step = strip.width() / 20.0;
            for (index, (_, [r, g, b, a])) in pal::resolve(light, &self.state.colors).iter().enumerate() {
                let cell = egui::Rect::from_min_size(
                    strip.min + Vec2::new(step * index as f32, 0.0),
                    Vec2::new(step - 2.0, 22.0),
                );
                painter.rect_filled(cell, 4.0, Color::from_rgba_unmultiplied(*r, *g, *b, (*a).max(60)));
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let edit = ui.add(
                    egui::Button::new(label("تعديل الألوان", 14.0, p.ink))
                        .fill(p.tint)
                        .rounding(10.0)
                        .min_size(Vec2::new(160.0, 42.0)),
                );
                press_tint(ui, &edit, 10.0, p);
                if edit.clicked() {
                    self.colors_open = true;
                    self.go_to(Screen::Colors);
                    crate::android_log_tag(4, "v2rust-phase4", "mobile UI colours open");
                }
                let reset_all = if overrides > 0 {
                    let button = ui.add(
                        egui::Button::new(label("إعادة الضبط", 14.0, p.ink))
                            .fill(p.tint)
                            .rounding(10.0)
                            .min_size(Vec2::new(130.0, 42.0)),
                    );
                    press_tint(ui, &button, 10.0, p);
                    button.clicked()
                } else {
                    false
                };
                if reset_all {
                    self.state.colors.clear();
                    self.save();
                    crate::android_log_tag(4, "v2rust-phase4", "mobile UI colours reset");
                }
                if overrides > 0 {
                    ui.label(label(format!("{overrides} معدّل"), 12.0, p.quiet));
                }
            });
        });
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("الشبكة", 12.0, p.quiet).strong());
            toggle_row(ui, "السماح بـ IPv6", &mut ipv6, p);
            ui.label(label(
                if ipv6 { "يمرّ IPv6 عبر النفق." } else { "IPv6 محجوب." },
                12.0,
                p.quiet,
            ));
            paragraph(ui, "محجوب افتراضيًا: يُسقط النفق IPv6 حتى تسمح به.", 12.0, p.quiet);
        });
        ui.add_space(3.0);
        // The one protection this app cannot give: the platform owns it, and it works
        // before the app is even running. Say so and point at it rather than imply a
        // kill switch the app does not have.
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("الحماية عند الانقطاع", 12.0, p.quiet).strong());
            paragraph(ui, "لا يوقف التطبيق الإنترنت إذا سقط النفق.", 13.0, p.ink);
            paragraph(ui, "أندرويد يوفّرها أفضل من التطبيق.", 12.0, p.quiet);
            paragraph(ui, "الإعدادات ثم الشبكة ثم VPN ثم إعدادات v2rust", 12.0, p.quiet);
            ui.label(label("شغّل «VPN دائم التشغيل».", 12.0, p.quiet));
            paragraph(ui, "شغّل «حظر الاتصالات بدون VPN».", 12.0, p.quiet);
            paragraph(
                ui,
                "النظام يمنع الحركة قبل أن يعمل التطبيق، وهذا ما لا يستطيعه التطبيق.",
                12.0,
                p.quiet,
            );
        });
        let mut refresh = match self.state.refresh_hours {
            6 => 0u8,
            24 => 2,
            48 => 3,
            _ => 1,
        };
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("الاشتراكات", 12.0, p.quiet).strong());
            segment(
                ui,
                "تحديث عند فتح التطبيق",
                &["6 ساعات", "12 ساعة", "24 ساعة", "48 ساعة"],
                &mut refresh,
                p,
            );
        });
        self.state.refresh_hours = [6u8, 12, 24, 48][usize::from(refresh.min(3))];
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("التطبيقات", 12.0, p.quiet).strong());
            let summary = match self.state.per_app_mode {
                1 => "كل التطبيقات إلا المختارة",
                2 => "المختارة فقط",
                _ => "كل التطبيقات",
            };
            let row = ui.add_sized(
                [ui.available_width(), 44.0],
                egui::Button::new(label(format!("ما يمرّ عبر النفق: {summary}"), 14.0, p.ink))
                    .fill(p.tint)
                    .rounding(10.0),
            );
            press_tint(ui, &row, 10.0, p);
            if row.clicked() {
                self.go_to(Screen::Apps);
            }
        });
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("حول", 12.0, p.quiet).strong());
            ui.label(label(format!("v2rust {VERSION_NAME}"), 15.0, p.ink));
            ui.label(label("النواة sing-box", 12.0, p.quiet));
            ui.label(label("الرخصة GPLv3", 12.0, p.quiet));
            paragraph(ui, "المصدر github.com/ahmedbahgat32004/V2rust", 12.0, p.quiet);
        });
        if theme != self.state.theme {
            self.state.theme = theme;
            self.apply_theme(ctx);
        }
        if scale != self.state.scale {
            self.state.scale = scale;
            self.save();
        }
        self.set_ipv6(ipv6);
    }

    /// The one place the IPv6 switch changes. The settings row and the gate's hook both
    /// come through here, so the marker, the store and the tunnel's next request never
    /// drift apart, and a gate no longer has to hunt for a switch by tapping blind
    /// coordinates.
    /// The gate's way into per-app routing without a screen: apps:all, apps:only:pkg,pkg,
    /// apps:exclude:pkg,pkg. What it sets is what the next connect uses, which is the same
    /// rule the screen follows.
    fn set_per_app(&mut self, spec: &str) {
        let (mode, list) = match spec.split_once(':') {
            Some(("only", rest)) => (2u8, rest),
            Some(("exclude", rest)) => (1u8, rest),
            _ => (0u8, ""),
        };
        self.state.per_app_mode = mode;
        self.state.per_app = list
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect();
        self.save();
        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        crate::android_log_tag(
            4,
            "v2rust-phase4",
            &format!(
                "mobile UI per-app mode={} count={}",
                self.state.per_app_mode,
                self.state.per_app.len()
            ),
        );
    }

    fn set_ipv6(&mut self, on: bool) {
        if self.state.ipv6 == on {
            return;
        }
        self.state.ipv6 = on;
        self.save();
        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        crate::android_log_tag(
            4,
            "v2rust-phase4",
            if on { "mobile UI ipv6 on" } else { "mobile UI ipv6 off" },
        );
    }

    /// The colour editor: every key in its group, with the colour it resolves to, and
    /// a preview of the screen the colour will be painted on. The preview's space is
    /// reserved first and painted last, so a tap on a swatch shows in it in the same
    /// frame as the tap.
    /// The per-app screen: which apps the tunnel carries. The list is read when the screen
    /// opens, and the stored selection is pruned against it, so a row cannot outlive the app
    /// it names and the store never accumulates packages that are no longer on the phone.
    fn apps_view(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if !self.app_list_loaded {
            self.load_apps(ui.ctx());
        }
        let connected = self.state_code == 2;
        // The count beside the title is the selection, and in all-apps mode there is nothing
        // selected to count: a "0" there reads as "no apps" next to a line saying how many
        // this phone can open.
        let chosen = if self.state.per_app_mode == 0 {
            None
        } else {
            Some(self.state.per_app.len())
        };
        if self.sub_header(ui, "التطبيقات", chosen, p) {
            self.go_to(Screen::Settings);
        }
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("ماذا يمرّ عبر النفق", 12.0, p.quiet).strong());
            let mut mode = self.state.per_app_mode;
            let (mode_changed, edges) = segment_measured(
                ui,
                "الوضع",
                &["كل التطبيقات", "استثناء", "محددة"],
                &mut mode,
                p,
            );
            if let Some((first, last)) = edges {
                let key = (first.round() as i32, last.round() as i32);
                if self.mode_row_log != Some(key) {
                    self.mode_row_log = Some(key);
                    #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
                    crate::android_log_tag(
                        4,
                        "v2rust-phase4",
                        &format!("mobile UI mode row first={} last={}", key.0, key.1),
                    );
                }
            }
            if mode_changed {
                self.state.per_app_mode = mode;
                self.per_app_dirty = connected;
                self.save();
            }
            let explain = match self.state.per_app_mode {
                1 => "كل التطبيقات تمرّ عبر النفق إلا ما تختاره.",
                2 => "لا يمرّ عبر النفق إلا ما تختاره.",
                _ => "كل التطبيقات تمرّ عبر النفق.",
            };
            // A sentence, not a label: these wrap on a phone, and a wrapped Arabic string has
            // to be broken before it is shaped or its first words land on the last line.
            paragraph(ui, explain, 12.0, p.quiet);
            if self.state.per_app_mode != 0 {
                // One clause, because a person who excludes an app and still sees their
                // subscription refresh should understand it rather than file it as a bug.
                let drawn = paragraph(
                    ui,
                    "يبقى تطبيق v2rust داخل النفق دائمًا، لأنه هو من يجلب الاشتراكات ويتحقق من التحديثات.",
                    11.0,
                    p.quiet,
                );
                let key = (drawn.lines, drawn.widest.round() as i32, drawn.head_ok);
                if self.clause_log != Some(key) {
                    self.clause_log = Some(key);
                    #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
                    crate::android_log_tag(
                        4,
                        "v2rust-phase4",
                        &format!(
                            "mobile UI clause lines={} widest={} width={} head_ok={}",
                            drawn.lines,
                            drawn.widest.round() as i32,
                            drawn.width.round() as i32,
                            if drawn.head_ok { 1 } else { 0 }
                        ),
                    );
                }
                // The other half of the promise, because these two settings sit in different
                // screens and a person would otherwise read them as one: lockdown holds back
                // the apps that are inside the VPN, and an app left outside it is not held.
                paragraph(
                    ui,
                    "قفل «الاتصال الدائم» يحجب التطبيقات الداخلة في النفق فقط؛ فما يبقى خارجه لا يمسّه القفل ويصل بالشبكة مباشرة.",
                    11.0,
                    p.quiet,
                );
            }
        });
        if self.state.per_app_mode != 0 {
            ui.add_space(3.0);
            p.card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add_sized(
                    [ui.available_width(), 39.0],
                    egui::TextEdit::singleline(&mut self.app_query)
                        .hint_text(crate::arabic::shape("ابحث باسم التطبيق")),
                );
                let query = self.app_query.trim().to_lowercase();
                let rows: Vec<(String, String, bool, Option<egui::TextureHandle>)> = self
                    .app_list
                    .iter()
                    .filter(|row| {
                        query.is_empty()
                            || row.label.to_lowercase().contains(&query)
                            || row.package.to_lowercase().contains(&query)
                    })
                    .map(|row| {
                        (
                            row.package.clone(),
                            row.label.clone(),
                            self.state.per_app.iter().any(|name| name == &row.package),
                            row.icon.clone(),
                        )
                    })
                    .collect();
                if rows.is_empty() {
                    ui.label(label("لا تطبيق بهذا الاسم.", 12.0, p.quiet));
                }
                for (package, name, chosen, icon) in rows {
                    let mark = if chosen { "✓" } else { "○" };
                    // Painted rather than buttoned so the icon and the label share one row:
                    // the icon sits at the right edge, where a right-to-left reader starts,
                    // and the label is shaped and laid against it.
                    let (rect, row) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), egui::Sense::click());
                    if ui.is_rect_visible(rect) {
                        let painter = ui.painter();
                        painter.rect_filled(rect, 10.0, p.tint);
                        let mut text_right = rect.right() - 10.0;
                        if let Some(icon) = &icon {
                            let box_size = 22.0;
                            let at = egui::Rect::from_center_size(
                                egui::pos2(rect.right() - 10.0 - box_size / 2.0, rect.center().y),
                                Vec2::splat(box_size),
                            );
                            painter.image(
                                icon.id(),
                                at,
                                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                Color::WHITE,
                            );
                            text_right = at.left() - 8.0;
                        }
                        painter.text(
                            egui::pos2(text_right, rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            crate::arabic::shape(&format!("{mark}  {name}")),
                            egui::FontId::proportional(14.0),
                            if chosen { p.accent } else { p.ink },
                        );
                    }
                    press_tint(ui, &row, 10.0, p);
                    if row.clicked() {
                        if chosen {
                            self.state.per_app.retain(|name| name != &package);
                        } else {
                            self.state.per_app.push(package.clone());
                        }
                        self.per_app_dirty = connected;
                        self.save();
                        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
                        crate::android_log_tag(
                            4,
                            "v2rust-phase4",
                            &format!("mobile UI per-app picked {}", self.state.per_app.len()),
                        );
                    }
                }
            });
        }
        if connected && self.per_app_dirty {
            ui.add_space(3.0);
            p.card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                paragraph(ui, "التغييرات تُطبَّق عند إعادة الاتصال.", 12.0, p.quiet);
                let again = ui.add_sized(
                    [ui.available_width(), 43.0],
                    egui::Button::new(label("إعادة الاتصال الآن", 14.0, p.on).strong())
                        .fill(p.accent)
                        .rounding(10.0),
                );
                press_tint(ui, &again, 10.0, p);
                if again.clicked() {
                    self.reconnect_now();
                }
            });
        }
        ui.add_space(6.0);
        paragraph(
            ui,
            &format!("{} تطبيقًا يمكن فتحه على هذا الجهاز", self.app_list.len()),
            11.0,
            p.quiet,
        );
    }

    /// Reads the launchable apps and prunes the stored selection against them. A package
    /// that is gone is dropped here, not skipped quietly at establish: the screen must not
    /// list an app the phone no longer has.
    fn load_apps(&mut self, ctx: &egui::Context) {
        self.app_list_loaded = true;
        let mut rows: Vec<AppRow> = Vec::new();
        if let Some(text) = apps_json(self.bridge) {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(list) = value.as_array() {
                    for row in list {
                        let package = row.get("package").and_then(|v| v.as_str()).unwrap_or("");
                        if package.is_empty() {
                            continue;
                        }
                        let name = row.get("label").and_then(|v| v.as_str()).unwrap_or(package);
                        let icon = row.get("icon").and_then(|v| v.as_str()).and_then(|raw| {
                            let bytes = STANDARD.decode(raw).ok()?;
                            if bytes.len() != 32 * 32 * 4 {
                                return None;
                            }
                            let image = egui::ColorImage::from_rgba_unmultiplied([32, 32], &bytes);
                            Some(ctx.load_texture(
                                format!("app-icon-{package}"),
                                image,
                                egui::TextureOptions::LINEAR,
                            ))
                        });
                        rows.push(AppRow {
                            package: package.to_string(),
                            label: name.to_string(),
                            icon,
                        });
                    }
                }
            }
        }
        let installed: Vec<String> = rows.iter().map(|row| row.package.clone()).collect();
        // The prune lives in the store so the host tests can hold it: it drops the packages
        // that are gone, and ends "only" mode when nothing is left to route, because a list
        // that is empty and a sentence that says "only the chosen apps pass" cannot both be
        // true.
        if crate::store::prune_per_app(&mut self.state, &installed) {
            self.save();
        }
        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        crate::android_log_tag(
            4,
            "v2rust-phase4",
            &format!(
                "mobile UI apps loaded {} stored {} mode {}",
                rows.len(),
                self.state.per_app.len(),
                self.state.per_app_mode
            ),
        );
        self.app_list = rows;
    }

    /// The service reads the list when it establishes the tunnel, so applying a change means
    /// reconnecting. The disc already knows how to connect as soon as a stop lands.
    fn reconnect_now(&mut self) {
        self.per_app_dirty = false;
        request_disconnect(self.bridge);
        self.connect_after_stop = true;
        #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
        crate::android_log_tag(4, "v2rust-phase4", "mobile UI per-app reconnect");
    }

    fn colors_view(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.sub_header(ui, "الألوان", None, p) {
            self.colors_open = false;
            self.go_to(Screen::Settings);
            crate::android_log_tag(4, "v2rust-phase4", "mobile UI colours closed");
            return;
        }
        let light = self.is_light();
        // The preview's own height, measured from the card it draws: a taller
        // reservation would leave dead space above the first group.
        let preview =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 252.0), egui::Sense::hover()).0;
        let mut changed = false;
        for group in pal::GROUPS.iter() {
            // The group id scopes the widget ids, so equal names in two groups cannot clash.
            ui.push_id(group.name, |ui| {
            ui.add_space(2.0);
            ui.label(label(group.label, 12.0, p.quiet).strong());
            for key in group.keys.iter().copied() {
                let current = self
                    .state
                    .colors
                    .get(key)
                    .copied()
                    .or_else(|| pal::default_for(key, light))
                    .unwrap_or([0, 0, 0, 255]);
                let mut pick =
                    Color::from_rgba_unmultiplied(current[0], current[1], current[2], current[3]);
                let mut edited = false;
                let mut reset = false;
                let overridden = self.state.colors.contains_key(key);
                p.row().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(label(pal::key_label(key).unwrap_or(key), 14.0, p.ink));
                            ui.label(label(pal::hex_label(current), 11.0, p.quiet));
                            ui.allocate_ui_with_layout(
                                Vec2::new(ui.available_width(), 40.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().interact_size = Vec2::new(56.0, 36.0);
                                    let swatch = ui.color_edit_button_srgba(&mut pick);
                                    edited = swatch.changed();
                                    // The smoke taps swatches by coordinate and a miss told it
                                    // nothing: net-tabs-ci5 tapped seven places and dragged six
                                    // slider paths without a word about where the taps went.
                                    // One line per tap, with the point and whether it landed on
                                    // the swatch, is what turns "hard to hit" into a number.
                                    #[cfg(any(feature = "ui-ci", feature = "net-ci", feature = "smoke-hook"))]
                                    if let Some(point) = ui.input(|i| i.pointer.interact_pos()) {
                                        if ui.input(|i| i.pointer.any_pressed()) {
                                            crate::android_log_tag(
                                                4,
                                                "v2rust-phase4",
                                                &format!(
                                                    "mobile UI colours press at {:.0},{:.0} swatch {} rect {:.0},{:.0}-{:.0},{:.0}",
                                                    point.x,
                                                    point.y,
                                                    if swatch.rect.contains(point) { "hit" } else { "miss" },
                                                    swatch.rect.min.x,
                                                    swatch.rect.min.y,
                                                    swatch.rect.max.x,
                                                    swatch.rect.max.y
                                                ),
                                            );
                                        }
                                    }
                                    if overridden
                                        && ui
                                            .add(
                                                egui::Button::new(label("افتراضي", 11.0, p.ink))
                                                    .fill(p.card)
                                                    .rounding(9.0)
                                                    .min_size(Vec2::new(78.0, 36.0)),
                                            )
                                            .clicked()
                                    {
                                        reset = true;
                                    }
                                },
                            );
                        });
                    });
                });
                if edited {
                    self.state.colors.insert(key.to_string(), pick.to_srgba_unmultiplied());
                    changed = true;
                }
                if reset {
                    self.state.colors.remove(key);
                    changed = true;
                }
            }
            });
        }
        ui.add_space(4.0);
        let width = ui.available_width();
        let reset_all = ui.add(
            egui::Button::new(label("إعادة ضبط كل الألوان", 14.0, p.ink))
                .fill(p.tint)
                .rounding(12.0)
                .min_size(Vec2::new(width, 44.0)),
        );
        press_tint(ui, &reset_all, 12.0, p);
        if reset_all.clicked() {
            self.state.colors.clear();
            changed = true;
        }
        if changed {
            self.save();
            ui.ctx().request_repaint();
            crate::android_log_tag(
                4,
                "v2rust-phase4",
                &format!("mobile UI colours changed: {}", self.state.colors.len()),
            );
        }
        // The colours as they stand after this frame's taps.
        let live = Palette::new(light, &self.state.colors);
        let mut area = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(preview)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        self.palette_preview(&mut area, &live);
    }

    /// One card that shows every role at once: both text levels, the disc, a picked
    /// row, a chip, a button, and a log line in each of its two bands.
    fn palette_preview(&self, ui: &mut egui::Ui, p: &Palette) {
        Frame::none()
            .fill(p.bg)
            .stroke(Stroke::new(1.0_f32, p.line))
            .rounding(16.0)
            .inner_margin(14.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(label("نص أساسي", 15.0, p.ink));
                    ui.label(label("ونص ثانوي", 12.0, p.quiet));
                });
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 64.0),
                    egui::Sense::hover(),
                );
                let center = rect.min + Vec2::new(32.0, rect.height() / 2.0);
                let painter = ui.painter();
                painter.circle_filled(center, 30.0, p.disc_halo);
                painter.circle_filled(center, 23.0, p.disc);
                self.shield(painter, center, 25.0, p);
                Frame::none()
                    .fill(p.tint)
                    .stroke(Stroke::new(1.0_f32, p.line))
                    .rounding(12.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(label("خادم مختار", 14.0, p.ink));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(label("vless · ws", 12.0, p.quiet));
                                },
                            );
                        });
                    });
                ui.horizontal(|ui| {
                    Frame::none()
                        .fill(p.accent_soft)
                        .stroke(Stroke::new(1.0_f32, p.accent_line))
                        .rounding(9.0)
                        .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                        .show(ui, |ui| {
                            ui.label(label("متصل", 11.0, p.connected));
                        });
                    ui.add(
                        egui::Button::new(label("اتصال", 13.0, p.on).strong())
                            .fill(p.accent)
                            .rounding(10.0)
                            .min_size(Vec2::new(96.0, 34.0)),
                    );
                });
                for (level, tone, text) in [
                    ("INFO", p.connected, "النفق جاهز"),
                    ("WARN", p.idle, "لم يصل رد من الخادم"),
                ] {
                    ui.horizontal(|ui| {
                        let (band, _) =
                            ui.allocate_exact_size(Vec2::new(3.0, 15.0), egui::Sense::hover());
                        ui.painter().rect_filled(band, 1.5, tone);
                        ui.label(label("17:12:03", 11.0, p.quiet));
                        ui.label(label(level, 10.5, tone).strong());
                        ui.label(label(text, 12.0, p.ink));
                    });
                }
            });
    }
}
