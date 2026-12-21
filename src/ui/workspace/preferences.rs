//! What the user can change about Sail, in one place.

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    MouseButton, PathPromptOptions, SharedString, Window, div, prelude::*, rgb, rgba,
};

use super::{
    Workspace, ZOOM_STEP,
    popups::Popup,
    shortcuts::{Shortcuts, key_cap},
    status_bar, zoom_by,
};
use crate::{
    assets::Icon,
    k8s::{LogRange, kubeconfig, tunnel},
    settings::{self, LogDefaults, ThemeChoice},
    ui::session::set_read_only,
    ui::{
        commands::*,
        components::{icon, icon_button, nav_row, tooltip},
        theme,
    },
    update::{self, Status, VERSION},
};

const SWITCH_WIDTH: f32 = 30.0;
const SWITCH_HEIGHT: f32 = 18.0;
const KNOB_SIZE: f32 = 14.0;
/// How far the groups of shortcuts are in from their page.
const SUBPAGE_INDENT: f32 = 33.0;

/// What the settings show, picked in their sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    General,
    Appearance,
    Logs,
    Clusters,
    Shortcuts,
}

impl Page {
    const ALL: [Self; 5] = [
        Self::General,
        Self::Appearance,
        Self::Logs,
        Self::Clusters,
        Self::Shortcuts,
    ];

    /// The heading that the page is under in the sidebar.
    fn section(self) -> &'static str {
        match self {
            Self::General | Self::Appearance | Self::Logs => "App",
            Self::Clusters => "Clusters",
            Self::Shortcuts => "Keyboard",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Logs => "Logs",
            Self::Clusters => "Clusters",
            Self::Shortcuts => "Shortcuts",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Settings,
            Self::Appearance => Icon::Gauge,
            Self::Logs => Icon::Logs,
            Self::Clusters => Icon::Wheel,
            Self::Shortcuts => Icon::Keyboard,
        }
    }
}

pub(super) struct Dismissed;

pub(super) struct Preferences {
    focus_handle: FocusHandle,
    page: Page,
    shortcuts: Entity<Shortcuts>,
    /// Whether the sidebar lists the groups of shortcuts.
    groups_expanded: bool,
}

impl EventEmitter<Dismissed> for Preferences {}

impl Preferences {
    fn new(page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            focus_handle: cx.focus_handle(),
            page,
            shortcuts: cx.new(Shortcuts::new),
            groups_expanded: page == Page::Shortcuts,
        };
        this.open(page, window, cx);
        this
    }

    fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        if page == Page::Shortcuts {
            self.groups_expanded = true;
        }
        // Searching the shortcuts takes typing right away.
        let focus = match page {
            Page::Shortcuts => self.shortcuts.focus_handle(cx),
            _ => self.focus_handle.clone(),
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn open_group(&mut self, group: Option<Group>, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcuts
            .update(cx, |shortcuts, cx| shortcuts.show(group, cx));
        self.open(Page::Shortcuts, window, cx);
    }

    fn cycle_group(&mut self, step: usize, cx: &mut Context<Self>) {
        if self.page == Page::Shortcuts {
            self.shortcuts
                .update(cx, |shortcuts, cx| shortcuts.cycle_group(step, cx));
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shown_group = self.shortcuts.read(cx).group();
        let mut rows = Vec::new();
        let mut section = "";
        for page in Page::ALL {
            if page.section() != section {
                section = page.section();
                rows.push(sidebar_heading(section, rows.is_empty()));
            }
            // A group that is folded away is shown as its page.
            let selected = self.page == page
                && (page != Page::Shortcuts || shown_group.is_none() || !self.groups_expanded);
            rows.push(
                nav_row(page.label(), selected)
                    .when(!selected, |row| row.text_color(rgb(theme::colors().muted)))
                    .on_click(cx.listener(move |this, _, window, cx| match page {
                        Page::Shortcuts => this.open_group(None, window, cx),
                        page => this.open(page, window, cx),
                    }))
                    .child(icon(
                        page.icon(),
                        if selected {
                            theme::colors().accent
                        } else {
                            theme::colors().muted
                        },
                    ))
                    .child(div().flex_1().min_w_0().truncate().child(page.label()))
                    .when(page == Page::Shortcuts, |row| {
                        row.child(self.render_expander(cx))
                    })
                    .into_any_element(),
            );
        }
        // The groups of shortcuts, under their page.
        let groups = if self.groups_expanded {
            &Group::ALL[..]
        } else {
            &[]
        };
        for &group in groups {
            let selected = self.page == Page::Shortcuts && shown_group == Some(group);
            rows.push(
                nav_row(group.label(), selected)
                    .pl(theme::scaled(SUBPAGE_INDENT))
                    .when(!selected, |row| row.text_color(rgb(theme::colors().muted)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_group(Some(group), window, cx);
                    }))
                    .child(group.label())
                    .into_any_element(),
            );
        }
        div()
            .id("pages")
            .flex_none()
            .w(theme::scaled(210.))
            .py_2()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(rgb(theme::colors().border))
            .children(rows)
    }

    /// Folds the groups of shortcuts away, or lists them again.
    fn render_expander(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let glyph = if self.groups_expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        icon_button("expand-groups", glyph, theme::colors().muted)
            .size(theme::scaled(18.))
            .on_click(cx.listener(|this, _, _, cx| {
                // Not also a click on the page.
                cx.stop_propagation();
                this.groups_expanded = !this.groups_expanded;
                cx.notify();
            }))
    }

    fn render_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = |rows: Vec<AnyElement>| {
            div()
                .id("settings")
                .size_full()
                .overflow_y_scroll()
                .children(rows)
                .into_any_element()
        };
        match self.page {
            Page::General => settings(vec![self.render_version(cx), self.render_updates(cx)]),
            Page::Appearance => settings(vec![
                self.render_theme(cx),
                self.render_zoom(cx),
                self.render_pane_sizes(cx),
                page_heading("Font of data"),
                self.render_mono_size(),
                self.render_mono_font(),
            ]),
            Page::Logs => {
                let mut rows = vec![self.render_log_range(cx)];
                rows.extend(self.render_log_switches(cx));
                rows.push(note(
                    "Logs start so in tabs opened from now on; 0–6, t and w change them while you read them",
                ));
                settings(rows)
            }
            Page::Clusters => {
                let mut rows = vec![self.render_read_only(cx)];
                rows.extend(self.render_writable(cx));
                rows.extend(self.render_jump_hosts(cx));
                rows.push(page_heading("Kubeconfig"));
                rows.extend(self.render_kubeconfigs(cx));
                settings(rows)
            }
            Page::Shortcuts => self.shortcuts.clone().into_any_element(),
        }
    }

    fn render_updates(&self, cx: &mut Context<Self>) -> AnyElement {
        let checks = settings::checks_for_updates(cx);
        row(
            "Update automatically",
            "Look for a newer release once a day, and install it in the background",
            switch("check-for-updates", checks)
                .on_click(cx.listener(move |_, _, _, cx| {
                    settings::set_checks_for_updates(!checks, cx);
                    update::follow_settings(cx);
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// The kubeconfig files that Sail reads, and the files and folders that the user added.
    fn render_kubeconfigs(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let files = kubeconfig::files();
        let count = |entry: &Path| match files.context_count(entry) {
            0 if !entry.exists() => "Missing".to_string(),
            0 => "No contexts".into(),
            1 => "1 context".into(),
            count => format!("{count} contexts"),
        };
        let origin = if kubeconfig::uses_variable() {
            "From KUBECONFIG"
        } else {
            "Where kubectl looks"
        };
        let mut rows: Vec<AnyElement> = kubeconfig::base()
            .into_iter()
            .map(|path| {
                let description = format!("{origin} · {}", count(&path));
                row(
                    mono(display_path(&path)),
                    description,
                    div().into_any_element(),
                )
            })
            .collect();
        for (ix, entry) in settings::kubeconfigs(cx).into_iter().enumerate() {
            let kind = if entry.is_dir() { "Folder" } else { "File" };
            let description = format!("{kind} · {}", count(&entry));
            let remove = icon_button(
                ("remove-kubeconfig", ix),
                Icon::Close,
                theme::colors().muted,
            )
            .tooltip(tooltip("Stop reading it", ""))
            .on_click(cx.listener(move |_, _, _, cx| {
                let mut entries = settings::kubeconfigs(cx);
                if ix < entries.len() {
                    entries.remove(ix);
                }
                set_kubeconfigs(entries, cx);
            }));
            rows.push(row(
                mono(display_path(&entry)),
                description,
                remove.into_any_element(),
            ));
        }
        if let Some(error) = files.error() {
            rows.push(row(
                "A file could not be read",
                error.to_string(),
                div().into_any_element(),
            ));
        }
        let add = button("add-kubeconfig", "Add…").on_click(cx.listener(|_, _, _, cx| {
            let picked = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: true,
                multiple: true,
                prompt: Some("Add".into()),
            });
            cx.spawn(async move |this, cx| {
                let Ok(Ok(Some(picked))) = picked.await else {
                    return;
                };
                this.update(cx, |_, cx| {
                    let mut entries = settings::kubeconfigs(cx);
                    for path in picked {
                        if !entries.contains(&path) {
                            entries.push(path);
                        }
                    }
                    set_kubeconfigs(entries, cx);
                })
                .ok();
            })
            .detach();
        }));
        rows.push(row(
            "Add files or folders",
            "Every kubeconfig right in a folder is read; contexts from all of them are listed together",
            add.into_any_element(),
        ));
        rows
    }

    /// The clusters that the user always lets Sail change.
    fn render_writable(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let contexts = settings::writable_contexts(cx);
        if contexts.is_empty() || !settings::opens_read_only(cx) {
            return Vec::new();
        }
        let mut rows = vec![page_heading("Always allowed")];
        for (ix, context) in contexts.into_iter().enumerate() {
            let forget = context.clone();
            let remove = icon_button(("forget-writable", ix), Icon::Close, theme::colors().muted)
                .tooltip(tooltip("Make it read-only, and ask before changing it", ""))
                .on_click(cx.listener(move |_, _, _, cx| {
                    settings::set_always_writable(&forget, false, cx);
                    set_read_only(&forget, true, cx);
                }));
            rows.push(row(
                mono(context),
                "Opens with changes allowed",
                remove.into_any_element(),
            ));
        }
        rows
    }

    /// The clusters that are reached through an SSH host.
    fn render_jump_hosts(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hosts = settings::jump_hosts(cx);
        if hosts.is_empty() {
            return Vec::new();
        }
        let mut rows = vec![page_heading("Through SSH")];
        for (ix, (context, host)) in hosts.into_iter().enumerate() {
            let forget = context.clone();
            let remove = icon_button(("forget-jump-host", ix), Icon::Close, theme::colors().muted)
                .tooltip(tooltip("Reach it directly", ""))
                .on_click(cx.listener(move |_, _, _, cx| {
                    settings::set_jump_host(&forget, None, cx);
                    tunnel::set_hosts(settings::jump_hosts(cx));
                    cx.refresh_windows();
                }));
            rows.push(row(
                mono(context),
                format!("Reached through {host}"),
                remove.into_any_element(),
            ));
        }
        rows.push(note(
            "Change it from the Cluster menu; ssh logs in with your keys or agent, without asking",
        ));
        rows
    }

    fn render_read_only(&self, cx: &mut Context<Self>) -> AnyElement {
        let read_only = settings::opens_read_only(cx);
        row(
            "Open clusters read-only",
            "Ask before the first change to a cluster, such as deleting or editing",
            switch("open-read-only", read_only)
                .on_click(cx.listener(move |_, _, _, cx| {
                    settings::set_opens_read_only(!read_only, cx);
                    // Tabs that the user has not switched follow at once.
                    cx.refresh_windows();
                }))
                .into_any_element(),
        )
    }

    /// This release, whether there is a newer one, and a way to look now.
    fn render_version(&self, cx: &mut Context<Self>) -> AnyElement {
        let status = update::status(cx);
        let description = match &status {
            Status::Idle => "Look for a newer release now".to_string(),
            Status::Checking => "Looking for a newer release…".into(),
            Status::UpToDate => "Up to date".into(),
            Status::Installing(release) => format!("Installing {}…", release.version),
            Status::Installed(release) => {
                format!(
                    "{} is installed, and runs once Sail starts again",
                    release.version
                )
            }
            Status::Available(release) => format!("{} is out, to download", release.version),
            Status::Failed(error) => error.clone(),
        };
        let control = match status {
            Status::Installed(_) => button("restart", "Restart")
                .on_click(|_, window, cx| status_bar::restart(window, cx))
                .into_any_element(),
            Status::Available(release) => button("download", "Download")
                .on_click(move |_, _, cx| cx.open_url(&release.url))
                .into_any_element(),
            Status::Checking | Status::Installing(_) => button("check-now", "Check now")
                .text_color(rgb(theme::colors().faint))
                .cursor_default()
                .into_any_element(),
            _ => button("check-now", "Check now")
                .on_click(|_, _, cx| update::check_now(cx))
                .into_any_element(),
        };
        row(format!("Sail {VERSION}"), description, control)
    }

    fn render_theme(&self, cx: &mut Context<Self>) -> AnyElement {
        let choices = [
            (ThemeChoice::System, "System"),
            (ThemeChoice::Light, "Light"),
            (ThemeChoice::Dark, "Dark"),
        ];
        let control = segmented(&choices, settings::theme(cx), |choice, cx| {
            settings::set_theme(choice, cx);
            theme::apply(cx);
        });
        row("Theme", "Light or dark, or as the system is", control)
    }

    fn render_log_range(&self, cx: &mut Context<Self>) -> AnyElement {
        let labels = LogRange::ALL.map(LogRange::label);
        let choices: Vec<_> = LogRange::ALL
            .into_iter()
            .zip(labels.iter().map(String::as_str))
            .collect();
        let control = segmented(&choices, settings::log_defaults(cx).range, |range, cx| {
            let logs = settings::log_defaults(cx);
            settings::set_log_defaults(LogDefaults { range, ..logs }, cx);
        });
        row(
            "Range",
            "Which lines logs show at first: the last ones, the first ones, or those of the last minutes",
            control,
        )
    }

    fn render_log_switches(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let logs = settings::log_defaults(cx);
        let set = move |change: fn(&mut LogDefaults)| {
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let mut logs = settings::log_defaults(cx);
                change(&mut logs);
                settings::set_log_defaults(logs, cx);
                cx.refresh_windows();
            }
        };
        vec![
            row(
                "Timestamps",
                "Show when each line was written",
                switch("log-timestamps", logs.timestamps)
                    .on_click(set(|logs| logs.timestamps = !logs.timestamps))
                    .into_any_element(),
            ),
            row(
                "Wrap long lines",
                "Rather than scroll sideways to read them",
                switch("log-wrap", logs.wrap)
                    .on_click(set(|logs| logs.wrap = !logs.wrap))
                    .into_any_element(),
            ),
        ]
    }

    fn render_zoom(&self, cx: &mut Context<Self>) -> AnyElement {
        let zoom = settings::layout(cx).zoom;
        let stepper = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                button("zoom-out", "−")
                    .tooltip(tooltip("Zoom out", shortcut(&ZoomOut)))
                    .on_click(cx.listener(|_, _, _, cx| zoom_by(-ZOOM_STEP, cx))),
            )
            .child(
                div()
                    .w(theme::scaled(48.))
                    .flex()
                    .justify_center()
                    .font_family(theme::mono())
                    .child(format!("{:.0}%", zoom * 100.)),
            )
            .child(
                button("zoom-in", "+")
                    .tooltip(tooltip("Zoom in", shortcut(&ZoomIn)))
                    .on_click(cx.listener(|_, _, _, cx| zoom_by(ZOOM_STEP, cx))),
            )
            .child(
                button("reset-zoom", "Reset")
                    .tooltip(tooltip("Reset zoom", shortcut(&ResetZoom)))
                    .on_click(cx.listener(|_, _, _, cx| {
                        settings::set_zoom(1.0, cx);
                        cx.refresh_windows();
                    })),
            );
        row(
            "Zoom",
            "How large to draw everything, in every window",
            stepper.into_any_element(),
        )
    }

    fn render_mono_size(&self) -> AnyElement {
        let size = theme::mono_size();
        let (smallest, largest) = (*theme::MONO_SIZES.start(), *theme::MONO_SIZES.end());
        let resize = move |by: f32| {
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let size = (theme::mono_size() + by).clamp(smallest, largest);
                set_mono(settings::mono_font(cx), size, cx);
            }
        };
        let stepper = div()
            .flex()
            .items_center()
            .gap_1()
            .child(button("smaller-mono", "−").on_click(resize(-1.)))
            .child(
                div()
                    .w(theme::scaled(48.))
                    .flex()
                    .justify_center()
                    .font_family(theme::mono())
                    .child(format!("{size:.0}")),
            )
            .child(button("larger-mono", "+").on_click(resize(1.)))
            .child(button("reset-mono", "Reset").on_click(|_, _, cx| {
                set_mono(None, theme::MONO_SIZE, cx);
            }));
        row(
            "Size",
            "For names, values, YAML, logs and shells; the zoom makes it larger too",
            stepper.into_any_element(),
        )
    }

    /// The fonts of data, each shown in itself.
    fn render_mono_font(&self) -> AnyElement {
        let current = theme::mono();
        let fonts = theme::MONO_FONTS.iter().enumerate().map(|(ix, font)| {
            let selected = font.family == &*current;
            let family = font.family;
            nav_row(("mono-font", ix), selected)
                .font_family(family)
                .text_size(theme::scaled(theme::MONO_SIZE + 1.))
                .on_click(move |_, _, cx| {
                    // The usual font is no choice of the user.
                    let font = (family != theme::MONO).then(|| family.to_string());
                    set_mono(font, theme::mono_size(), cx);
                })
                .child(div().flex_1().min_w_0().truncate().child(font.label))
                .child(
                    div()
                        .text_color(rgb(theme::colors().muted))
                        .child("0O 1lI {} => kube-system"),
                )
                .when(selected, |row| {
                    row.child(icon(Icon::Check, theme::colors().accent))
                })
        });
        div()
            .px(theme::scaled(theme::GUTTER))
            .py_2()
            .flex()
            .flex_col()
            .gap_1()
            .child("Font")
            .child(
                div()
                    .text_size(theme::scaled(11.))
                    .text_color(rgb(theme::colors().muted))
                    .child("JetBrains Mono and Source Code Pro come with Sail"),
            )
            .child(
                div()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(theme::colors().border))
                    .bg(rgb(theme::colors().background))
                    .children(fonts),
            )
            .into_any_element()
    }

    fn render_pane_sizes(&self, cx: &mut Context<Self>) -> AnyElement {
        row(
            "Pane sizes",
            "Give the explorer, details and bottom pane their first sizes again",
            button("reset-panes", "Reset")
                .on_click(cx.listener(|_, _, _, cx| {
                    settings::reset_pane_sizes(cx);
                    cx.refresh_windows();
                }))
                .into_any_element(),
        )
    }
}

/// A setting: what it is, what it does, and what changes it.
fn row(
    label: impl IntoElement,
    description: impl Into<SharedString>,
    control: AnyElement,
) -> AnyElement {
    div()
        .min_h(theme::scaled(52.))
        .px(theme::scaled(theme::GUTTER))
        .py_2()
        .flex()
        .items_center()
        .gap_4()
        .border_b_1()
        .border_color(rgb(theme::colors().border))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(label)
                .child(
                    div()
                        .text_size(theme::scaled(11.))
                        .text_color(rgb(theme::colors().muted))
                        .child(description.into()),
                ),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// A remark under the settings of a page.
fn note(text: &'static str) -> AnyElement {
    div()
        .px(theme::scaled(theme::GUTTER))
        .py_2()
        .text_size(theme::scaled(11.))
        .text_color(rgb(theme::colors().muted))
        .child(text)
        .into_any_element()
}

/// Buttons side by side, of which one is chosen.
fn segmented<T: Copy + PartialEq + 'static>(
    choices: &[(T, &str)],
    current: T,
    choose: fn(T, &mut App),
) -> AnyElement {
    let segments = choices.iter().enumerate().map(|(ix, &(choice, label))| {
        let selected = choice == current;
        div()
            .id(("segment", ix))
            .h_full()
            .px_3()
            .flex()
            .items_center()
            .rounded_sm()
            .cursor_pointer()
            .map(|segment| {
                if selected {
                    segment
                        .bg(rgb(theme::colors().selected))
                        .text_color(rgb(theme::colors().text))
                } else {
                    segment
                        .text_color(rgb(theme::colors().muted))
                        .hover(|segment| segment.bg(rgb(theme::colors().hover)))
                }
            })
            .on_click(move |_, _, cx| {
                choose(choice, cx);
                cx.refresh_windows();
            })
            .child(label.to_string())
    });
    div()
        .h(theme::scaled(26.))
        .p_0p5()
        .flex()
        .gap_0p5()
        .rounded_md()
        .border_1()
        .border_color(rgb(theme::colors().border))
        .children(segments)
        .into_any_element()
}

/// The name of a group of pages in the sidebar.
fn sidebar_heading(title: &'static str, is_first: bool) -> AnyElement {
    div()
        .px(theme::scaled(theme::GUTTER))
        .when(!is_first, |heading| heading.pt_3())
        .pb_1()
        .text_size(theme::scaled(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(theme::colors().muted))
        .child(title.to_uppercase())
        .into_any_element()
}

/// The name of a part of a page.
fn page_heading(title: &'static str) -> AnyElement {
    div()
        .px(theme::scaled(theme::GUTTER))
        .pt_4()
        .pb_1()
        .border_b_1()
        .border_color(rgb(theme::colors().border))
        .text_size(theme::scaled(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(theme::colors().muted))
        .child(title.to_uppercase())
        .into_any_element()
}

/// Uses this font of data and size from now on, and remembers them.
fn set_mono(font: Option<String>, size: f32, cx: &mut App) {
    let size = (size != theme::MONO_SIZE).then_some(size);
    settings::set_mono_font(font, size, cx);
    theme::apply_mono(cx);
}

/// Uses the files and folders of kubeconfigs from now on, and remembers them.
fn set_kubeconfigs(entries: Vec<PathBuf>, cx: &mut App) {
    kubeconfig::set_added(entries.clone());
    settings::set_kubeconfigs(entries, cx);
    cx.refresh_windows();
}

/// A path as people write it, with `~` for the home folder.
fn display_path(path: &Path) -> String {
    let home = std::env::home_dir();
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Text in the font of data, for a row's label.
fn mono(text: String) -> AnyElement {
    div()
        .font_family(theme::mono())
        .truncate()
        .child(text)
        .into_any_element()
}

fn switch(id: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
    let inset = (SWITCH_HEIGHT - KNOB_SIZE) / 2.0;
    div()
        .id(id)
        .w(theme::scaled(SWITCH_WIDTH))
        .h(theme::scaled(SWITCH_HEIGHT))
        .px(theme::scaled(inset))
        .flex()
        .items_center()
        .when(on, |track| track.justify_end())
        .rounded_full()
        .cursor_pointer()
        .bg(rgb(if on {
            theme::colors().accent
        } else {
            theme::colors().border
        }))
        .child(
            div()
                .size(theme::scaled(KNOB_SIZE))
                .rounded_full()
                .bg(rgb(if on {
                    theme::colors().background
                } else {
                    theme::colors().muted
                })),
        )
}

fn button(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(theme::scaled(26.))
        .px_3()
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(rgb(theme::colors().border))
        .cursor_pointer()
        .hover(|button| button.bg(rgb(theme::colors().hover)))
        .child(label)
}

impl Focusable for Preferences {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Preferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div()
            .w(theme::scaled(860.))
            .max_w_full()
            .h(theme::scaled(580.))
            .max_h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::colors().elevated))
            .border_1()
            .border_color(rgb(theme::colors().border))
            .rounded_lg()
            .shadow_lg()
            .overflow_hidden()
            .occlude()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(Dismissed)))
            .child(
                div()
                    .flex_none()
                    .h(theme::scaled(42.))
                    .px(theme::scaled(theme::GUTTER))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(theme::scaled(15.))
                    .border_b_1()
                    .border_color(rgb(theme::colors().border))
                    .child(icon(Icon::Settings, theme::colors().accent))
                    .child("Settings"),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.render_sidebar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.render_page(cx)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .p_2()
                    .flex()
                    .justify_end()
                    .border_t_1()
                    .border_color(rgb(theme::colors().border))
                    .child(
                        div()
                            .id("close")
                            .h(theme::scaled(28.))
                            .pl_3()
                            .pr_1()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(theme::colors().border))
                            .cursor_pointer()
                            .hover(|button| button.bg(rgb(theme::colors().hover)))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Dismissed)))
                            .child("Close")
                            .child(
                                div()
                                    .text_size(theme::scaled(11.))
                                    .child(key_cap("esc".into())),
                            ),
                    ),
            );
        div()
            .key_context(PREFERENCES_CONTEXT)
            .track_focus(&self.focus_handle)
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(theme::colors().scrim))
            .p(theme::scaled(16.))
            .flex()
            .items_center()
            .justify_center()
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(Dismissed)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.cycle_group(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                this.cycle_group(Group::ALL.len(), cx);
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(panel)
    }
}

impl Workspace {
    pub(super) fn show_preferences(
        &mut self,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let view = cx.new(|cx| Preferences::new(page, window, cx));
        let subscription = cx.subscribe_in(&view, window, |this, _, _: &Dismissed, window, cx| {
            this.popup = None;
            this.focus_content(window, cx);
            cx.notify();
        });
        self.popup = Some(Popup {
            view: view.into(),
            choices: Vec::new(),
            _loading: None,
            _subscription: subscription,
        });
        cx.notify();
    }
}
