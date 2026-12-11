use gpui::{
    App, AppContext, Bounds, Menu, MenuItem, QuitMode, TaskExt, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};
use gpui_platform::application;
use sail::{
    assets::Assets,
    settings,
    ui::{self, Quit, Workspace},
};

fn main() {
    // SAFETY: nothing has started another thread yet.
    #[cfg(unix)]
    unsafe {
        sail::shell_env::load();
    }

    // Contexts to open, one tab each.
    let contexts: Vec<String> = std::env::args().skip(1).collect();

    application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            settings::init(cx);
            ui::bind_keys(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.set_menus([Menu {
                name: "Sail".into(),
                items: vec![MenuItem::action("Quit Sail", Quit)],
                disabled: false,
            }]);

            let bounds = Bounds::centered(None, size(px(1440.0), px(860.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Sail".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            cx.open_window(options, |window, cx| {
                cx.new(|cx| Workspace::new(contexts, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
