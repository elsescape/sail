//! What Sail remembers between launches.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{App, Global, Task};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::k8s::{LogRange, Resource};

const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.0;
/// How long dragging has to pause before the layout is written to disk.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// The sizes of the panes around the table, before zooming, shared by all tabs.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Layout {
    pub left_width: f32,
    pub right_width: f32,
    /// Whether only a narrow strip is left of the pane.
    pub left_collapsed: bool,
    pub right_collapsed: bool,
    pub logs_height: f32,
    /// How much larger than normal to draw the interface.
    pub zoom: f32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            left_width: 340.0,
            right_width: 340.0,
            left_collapsed: false,
            right_collapsed: true,
            logs_height: 260.0,
            zoom: 1.0,
        }
    }
}

impl Layout {
    fn valid(self) -> Self {
        Self {
            zoom: self.zoom.clamp(MIN_ZOOM, MAX_ZOOM),
            ..self
        }
    }
}

/// Which theme to draw in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Light or dark, as the system is.
    #[default]
    System,
    Light,
    Dark,
}

/// A window to open again.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct SavedWindow {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The position of the tab on screen.
    pub active: usize,
    pub tabs: Vec<SavedTab>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SavedTab {
    pub context: String,
    /// Missing if the tab never got to show anything.
    pub view: Option<SavedView>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SavedView {
    pub resource: Resource,
    /// `None` is all namespaces.
    pub namespace: Option<String>,
}

/// What is written to disk.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
struct Saved {
    #[serde(flatten)]
    layout: Layout,
    /// The namespaces with keys of their own, by context.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    namespaces: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    windows: Vec<SavedWindow>,
    /// Whether to look for newer releases of Sail; yes unless it says no.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    check_for_updates: Option<bool>,
    #[serde(default, skip_serializing_if = "is_default")]
    theme: ThemeChoice,
    /// The font of data, if not the usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mono_font: Option<String>,
    /// Its size at a zoom of 1, if not the usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mono_size: Option<f32>,
    /// Whether clusters may only be changed once the user allows it; yes unless it says no.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open_read_only: Option<bool>,
    /// Files and folders of kubeconfigs, besides those of `KUBECONFIG`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    kubeconfigs: Vec<PathBuf>,
    /// How logs start, if not as usual.
    #[serde(default, skip_serializing_if = "LogDefaults::is_usual")]
    logs: LogDefaults,
    /// Contexts that the user always lets Sail change, even when clusters open read-only.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    writable: BTreeSet<String>,
    /// The SSH host that each context is reached through, if not directly.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    jump_hosts: BTreeMap<String, String>,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Default)]
struct Settings {
    saved: Saved,
    /// The windows that are open, by their ids.
    windows: BTreeMap<u64, SavedWindow>,
    /// Where they are saved; nothing is saved without it.
    path: Option<PathBuf>,
    /// A change that is yet to be saved.
    pending_save: Option<Task<()>>,
}

impl Global for Settings {}

/// Loads the saved settings, and saves later changes to them.
pub fn init(cx: &mut App) {
    let path = settings_path();
    let saved = path.as_deref().map(load).unwrap_or_default();
    cx.set_global(Settings {
        saved,
        path,
        ..Default::default()
    });
    // A change made just before quitting has not been saved yet.
    cx.on_app_quit(|cx| {
        if cx.default_global::<Settings>().pending_save.is_some() {
            save(cx);
        }
        async {}
    })
    .detach();
}

pub fn layout(cx: &App) -> Layout {
    cx.try_global::<Settings>()
        .map_or_else(Layout::default, |settings| settings.saved.layout)
}

/// Changes the layout of every tab, and remembers it for the next launch.
pub fn update_layout(cx: &mut App, change: impl FnOnce(&mut Layout)) {
    let mut layout = layout(cx);
    change(&mut layout);
    cx.default_global::<Settings>().saved.layout = layout.valid();
    save_later(cx);
}

/// Whether to look for newer releases of Sail on GitHub.
pub fn checks_for_updates(cx: &App) -> bool {
    cx.try_global::<Settings>()
        .is_none_or(|settings| settings.saved.check_for_updates != Some(false))
}

pub fn set_checks_for_updates(checks: bool, cx: &mut App) {
    // Only a no is written down, so that the default can still change.
    cx.default_global::<Settings>().saved.check_for_updates = (!checks).then_some(false);
    save_later(cx);
}

/// Whether clusters may only be changed once the user allows it.
pub fn opens_read_only(cx: &App) -> bool {
    cx.try_global::<Settings>()
        .is_none_or(|settings| settings.saved.open_read_only != Some(false))
}

pub fn set_opens_read_only(read_only: bool, cx: &mut App) {
    // Only a no is written down, as with updates.
    cx.default_global::<Settings>().saved.open_read_only = (!read_only).then_some(false);
    save_later(cx);
}

/// How logs start: what range of them, and whether with timestamps and wrapped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogDefaults {
    /// As [`LogRange::label`] has it: tail, head, 5m or 1h.
    #[serde(with = "log_range", skip_serializing_if = "is_default")]
    pub range: LogRange,
    #[serde(skip_serializing_if = "is_default")]
    pub timestamps: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub wrap: bool,
}

impl LogDefaults {
    fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

mod log_range {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::k8s::LogRange;

    pub fn serialize<S: Serializer>(range: &LogRange, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&range.label())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<LogRange, D::Error> {
        let label = String::deserialize(deserializer)?;
        Ok(LogRange::ALL
            .into_iter()
            .find(|range| range.label() == label)
            .unwrap_or_default())
    }
}

pub fn log_defaults(cx: &App) -> LogDefaults {
    cx.try_global::<Settings>()
        .map(|settings| settings.saved.logs)
        .unwrap_or_default()
}

pub fn set_log_defaults(logs: LogDefaults, cx: &mut App) {
    cx.default_global::<Settings>().saved.logs = logs;
    save_later(cx);
}

/// The contexts that the user always lets Sail change.
pub fn writable_contexts(cx: &App) -> BTreeSet<String> {
    cx.try_global::<Settings>()
        .map(|settings| settings.saved.writable.clone())
        .unwrap_or_default()
}

pub fn is_always_writable(context: &str, cx: &App) -> bool {
    cx.try_global::<Settings>()
        .is_some_and(|settings| settings.saved.writable.contains(context))
}

pub fn set_always_writable(context: &str, writable: bool, cx: &mut App) {
    let contexts = &mut cx.default_global::<Settings>().saved.writable;
    if writable {
        contexts.insert(context.to_string());
    } else {
        contexts.remove(context);
    }
    save_later(cx);
}

/// The SSH host of each context that is reached through one.
pub fn jump_hosts(cx: &App) -> BTreeMap<String, String> {
    cx.try_global::<Settings>()
        .map(|settings| settings.saved.jump_hosts.clone())
        .unwrap_or_default()
}

/// Reaches `context` through `host`, or directly. Takes effect when it connects next.
pub fn set_jump_host(context: &str, host: Option<String>, cx: &mut App) {
    let hosts = &mut cx.default_global::<Settings>().saved.jump_hosts;
    match host {
        Some(host) => hosts.insert(context.to_string(), host),
        None => hosts.remove(context),
    };
    save_later(cx);
}

/// The files and folders of kubeconfigs that the user added.
pub fn kubeconfigs(cx: &App) -> Vec<PathBuf> {
    cx.try_global::<Settings>()
        .map(|settings| settings.saved.kubeconfigs.clone())
        .unwrap_or_default()
}

pub fn set_kubeconfigs(kubeconfigs: Vec<PathBuf>, cx: &mut App) {
    cx.default_global::<Settings>().saved.kubeconfigs = kubeconfigs;
    save_later(cx);
}

/// The font of data that the user chose, if any.
pub fn mono_font(cx: &App) -> Option<String> {
    cx.try_global::<Settings>()
        .and_then(|settings| settings.saved.mono_font.clone())
}

/// Its size that the user chose, if any.
pub fn mono_size(cx: &App) -> Option<f32> {
    cx.try_global::<Settings>()
        .and_then(|settings| settings.saved.mono_size)
}

/// Chooses the font of data and its size; `None` for the usual ones.
pub fn set_mono_font(font: Option<String>, size: Option<f32>, cx: &mut App) {
    let saved = &mut cx.default_global::<Settings>().saved;
    saved.mono_font = font;
    saved.mono_size = size;
    save_later(cx);
}

pub fn theme(cx: &App) -> ThemeChoice {
    cx.try_global::<Settings>()
        .map(|settings| settings.saved.theme)
        .unwrap_or_default()
}

pub fn set_theme(theme: ThemeChoice, cx: &mut App) {
    cx.default_global::<Settings>().saved.theme = theme;
    save_later(cx);
}

/// Gives the panes the sizes they had at first, at the same zoom.
pub fn reset_pane_sizes(cx: &mut App) {
    update_layout(cx, |layout| {
        *layout = Layout {
            zoom: layout.zoom,
            ..Layout::default()
        };
    });
}

/// The namespaces that were used before in a context.
pub fn namespaces(context: &str, cx: &App) -> Vec<String> {
    cx.try_global::<Settings>()
        .and_then(|settings| settings.saved.namespaces.get(context).cloned())
        .unwrap_or_default()
}

pub fn set_namespaces(context: &str, namespaces: Vec<String>, cx: &mut App) {
    let saved = &mut cx.default_global::<Settings>().saved;
    saved.namespaces.insert(context.into(), namespaces);
    save_later(cx);
}

/// The windows of the last launch, or those that are open.
pub fn windows(cx: &App) -> Vec<SavedWindow> {
    cx.try_global::<Settings>()
        .map(|settings| settings.saved.windows.clone())
        .unwrap_or_default()
}

/// Remembers how a window is now, for the next launch.
pub fn remember_window(id: u64, window: SavedWindow, cx: &mut App) {
    let settings = cx.default_global::<Settings>();
    if settings.windows.get(&id) != Some(&window) {
        settings.windows.insert(id, window);
        save_windows(cx);
    }
}

pub fn forget_window(id: u64, cx: &mut App) {
    if cx
        .default_global::<Settings>()
        .windows
        .remove(&id)
        .is_some()
    {
        save_windows(cx);
    }
}

fn save_windows(cx: &mut App) {
    let settings = cx.default_global::<Settings>();
    settings.saved.windows = settings.windows.values().cloned().collect();
    save_later(cx);
}

fn save_later(cx: &mut App) {
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        cx.update(save);
    });
    cx.default_global::<Settings>().pending_save = Some(task);
}

/// Sets the zoom, as far as it makes sense.
pub fn set_zoom(zoom: f32, cx: &mut App) {
    // Steps of a tenth add up to something else than whole tenths.
    update_layout(cx, |layout| layout.zoom = (zoom * 10.0).round() / 10.0);
}

fn save(cx: &mut App) {
    let settings = cx.default_global::<Settings>();
    // When called by the pending save itself, the task is already past its last await.
    if let Some(task) = settings.pending_save.take() {
        task.detach();
    }
    if let Some(path) = &settings.path
        && let Err(error) = write(path, &settings.saved)
    {
        eprintln!("cannot save settings to {}: {error}", path.display());
    }
}

fn load(path: &Path) -> Saved {
    let json = fs::read(path).ok();
    let saved: Value = json
        .and_then(|json| serde_json::from_slice(&json).ok())
        .filter(Value::is_object)
        .unwrap_or_default();
    // What is wrong with one part should not cost the others.
    let windows = saved["windows"].as_array().into_iter().flatten();
    Saved {
        layout: part::<Layout>(&saved).unwrap_or_default().valid(),
        namespaces: part(&saved["namespaces"]).unwrap_or_default(),
        windows: windows.filter_map(part).collect(),
        check_for_updates: saved["check_for_updates"].as_bool(),
        theme: part(&saved["theme"]).unwrap_or_default(),
        mono_font: part(&saved["mono_font"]),
        mono_size: part(&saved["mono_size"]),
        open_read_only: saved["open_read_only"].as_bool(),
        kubeconfigs: part(&saved["kubeconfigs"]).unwrap_or_default(),
        writable: part(&saved["writable"]).unwrap_or_default(),
        logs: part(&saved["logs"]).unwrap_or_default(),
        jump_hosts: part(&saved["jump_hosts"]).unwrap_or_default(),
    }
}

fn part<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

fn write(path: &Path, saved: &Saved) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // Renaming keeps the old file intact if writing fails halfway.
    let unfinished = path.with_extension("json.tmp");
    fs::write(&unfinished, serde_json::to_vec_pretty(saved)?)?;
    fs::rename(unfinished, path)
}

fn settings_path() -> Option<PathBuf> {
    let folder = if cfg!(target_os = "macos") {
        PathBuf::from(env::var_os("HOME")?).join("Library/Application Support/Sail")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(env::var_os("APPDATA")?).join("Sail")
    } else if let Some(config) = env::var_os("XDG_CONFIG_HOME") {
        PathBuf::from(config).join("sail")
    } else {
        PathBuf::from(env::var_os("HOME")?).join(".config/sail")
    };
    Some(folder.join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn saves_the_layout_and_loads_it_again(cx: &mut TestAppContext) {
        let folder = env::temp_dir().join(format!("sail-settings-{}", std::process::id()));
        let path = folder.join("settings.json");
        assert_eq!(load(&path), Saved::default());

        let layout = Layout {
            left_width: 300.0,
            right_width: 640.0,
            left_collapsed: true,
            right_collapsed: false,
            logs_height: 180.0,
            zoom: 1.2,
        };
        cx.update(|cx| {
            cx.set_global(Settings {
                path: Some(path.clone()),
                ..Default::default()
            });
            update_layout(cx, |current| *current = layout);
            assert_eq!(super::layout(cx), layout);
            set_namespaces("dev", vec!["web".into()], cx);
            assert_eq!(namespaces("dev", cx), ["web"]);
            assert!(namespaces("prod", cx).is_empty());
            for (id, context) in [(2, "dev"), (1, "prod"), (3, "test")] {
                let view = SavedView {
                    resource: crate::k8s::CATALOG[1].resource(),
                    namespace: Some("web".into()),
                };
                let tab = SavedTab {
                    context: context.into(),
                    view: Some(view),
                };
                let window = SavedWindow {
                    tabs: vec![tab],
                    ..Default::default()
                };
                remember_window(id, window, cx);
            }
            forget_window(3, cx);
            assert!(checks_for_updates(cx));
            set_checks_for_updates(false, cx);
            assert!(!checks_for_updates(cx));
            assert_eq!(theme(cx), ThemeChoice::System);
            set_theme(ThemeChoice::Light, cx);
            assert!(opens_read_only(cx));
            set_opens_read_only(false, cx);
            set_kubeconfigs(vec!["/clusters".into()], cx);
            set_always_writable("dev", true, cx);
            set_jump_host("prod", Some("bastion".into()), cx);
            set_jump_host("dev", Some("other".into()), cx);
            set_jump_host("dev", None, cx);
            set_mono_font(Some("SF Mono".into()), Some(13.), cx);
            set_log_defaults(
                LogDefaults {
                    range: LogRange::Minutes(5),
                    timestamps: true,
                    wrap: false,
                },
                cx,
            );
        });
        cx.executor().advance_clock(SAVE_DELAY);
        cx.run_until_parked();
        let saved = load(&path);
        assert_eq!(saved.layout, layout);
        assert_eq!(saved.namespaces["dev"], ["web"]);
        assert_eq!(saved.check_for_updates, Some(false));
        assert_eq!(saved.theme, ThemeChoice::Light);
        assert_eq!(saved.open_read_only, Some(false));
        assert_eq!(saved.kubeconfigs, [PathBuf::from("/clusters")]);
        assert!(saved.writable.contains("dev"));
        assert_eq!(
            saved.jump_hosts,
            BTreeMap::from([("prod".to_string(), "bastion".to_string())])
        );
        assert_eq!(saved.mono_font.as_deref(), Some("SF Mono"));
        assert_eq!(saved.mono_size, Some(13.));
        assert_eq!(saved.logs.range, LogRange::Minutes(5));
        assert!(saved.logs.timestamps && !saved.logs.wrap);
        let tabs = saved.windows.iter().map(|window| &window.tabs[0]);
        let contexts: Vec<_> = tabs.map(|tab| tab.context.as_str()).collect();
        assert_eq!(contexts, ["prod", "dev"]);
        let view = saved.windows[0].tabs[0].view.as_ref().unwrap();
        assert_eq!(view.resource, crate::k8s::CATALOG[1].resource());

        cx.update(|cx| {
            set_checks_for_updates(true, cx);
            reset_pane_sizes(cx);
            let reset = Layout {
                zoom: 1.2,
                ..Layout::default()
            };
            assert_eq!(super::layout(cx), reset);
        });
        cx.executor().advance_clock(SAVE_DELAY);
        cx.run_until_parked();
        assert_eq!(load(&path).check_for_updates, None);

        fs::write(&path, r#"{"right_width": 640.0, "zoom": 0, "unknown": 1}"#).unwrap();
        assert_eq!(load(&path).layout.right_width, 640.0);
        assert_eq!(load(&path).layout.zoom, MIN_ZOOM);
        let json = r#"{"zoom": "big", "namespaces": {"dev": ["web"]}, "windows": [{"x": null},
            {"x": 1, "y": 2, "width": 800, "height": 600, "active": 0, "tabs": []}]}"#;
        fs::write(&path, json).unwrap();
        assert_eq!(load(&path).layout, Layout::default());
        assert_eq!(load(&path).namespaces["dev"], ["web"]);
        assert_eq!(load(&path).windows.len(), 1);
        fs::write(&path, "[1]").unwrap();
        assert_eq!(load(&path), Saved::default());
        fs::write(&path, "not json").unwrap();
        assert_eq!(load(&path), Saved::default());
        fs::remove_dir_all(folder).unwrap();
    }
}
