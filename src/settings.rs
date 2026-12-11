//! What Sail remembers between launches.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{App, Global, Task};
use serde::{Deserialize, Serialize};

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
            right_collapsed: false,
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

#[derive(Default)]
struct Settings {
    layout: Layout,
    /// Where the layout is saved; nothing is saved without it.
    path: Option<PathBuf>,
    /// A change that is yet to be saved.
    pending_save: Option<Task<()>>,
}

impl Global for Settings {}

/// Loads the saved settings, and saves later changes to them.
pub fn init(cx: &mut App) {
    let path = settings_path();
    let layout = path.as_deref().map(load).unwrap_or_default();
    cx.set_global(Settings {
        layout,
        path,
        pending_save: None,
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
        .map_or_else(Layout::default, |settings| settings.layout)
}

/// Changes the layout of every tab, and remembers it for the next launch.
pub fn update_layout(cx: &mut App, change: impl FnOnce(&mut Layout)) {
    let mut layout = layout(cx);
    change(&mut layout);
    let save_later = cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        cx.update(save);
    });
    let settings = cx.default_global::<Settings>();
    settings.layout = layout.valid();
    settings.pending_save = Some(save_later);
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
        && let Err(error) = write(path, &settings.layout)
    {
        eprintln!("cannot save settings to {}: {error}", path.display());
    }
}

fn load(path: &Path) -> Layout {
    fs::read(path)
        .ok()
        .and_then(|json| serde_json::from_slice::<Layout>(&json).ok())
        .unwrap_or_default()
        .valid()
}

fn write(path: &Path, layout: &Layout) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // Renaming keeps the old file intact if writing fails halfway.
    let unfinished = path.with_extension("json.tmp");
    fs::write(&unfinished, serde_json::to_vec_pretty(layout)?)?;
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
        assert_eq!(load(&path), Layout::default());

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
        });
        cx.executor().advance_clock(SAVE_DELAY);
        cx.run_until_parked();
        assert_eq!(load(&path), layout);

        fs::write(&path, r#"{"right_width": 640.0, "zoom": 0, "unknown": 1}"#).unwrap();
        assert_eq!(load(&path).right_width, 640.0);
        assert_eq!(load(&path).zoom, MIN_ZOOM);
        fs::write(&path, "not json").unwrap();
        assert_eq!(load(&path), Layout::default());
        fs::remove_dir_all(folder).unwrap();
    }
}
