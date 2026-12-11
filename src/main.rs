use gpui::{App, Menu, MenuItem, QuitMode};
use gpui_platform::application;
use sail::{
    assets::Assets,
    settings,
    ui::{self, Quit},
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

            ui::open_window(contexts, cx);
            cx.activate(true);
        });
}
