use gpui::{App, Menu, MenuItem, QuitMode};
use gpui_platform::application;
use sail::{
    assets::Assets,
    k8s, settings,
    ui::{self, Quit, ShowPreferences},
    update,
};

fn main() {
    // SAFETY: nothing has started another thread yet.
    #[cfg(unix)]
    unsafe {
        sail::shell_env::load();
    }

    // Contexts to open, one tab each, rather than what was open last.
    let contexts: Vec<String> = std::env::args().skip(1).collect();

    application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            settings::init(cx);
            k8s::kubeconfig::set_added(settings::kubeconfigs(cx));
            ui::apply_theme(cx);
            update::init(cx);
            ui::bind_keys(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.set_menus([Menu {
                name: "Sail".into(),
                items: vec![
                    // macOS calls it Settings… whatever it is named here.
                    MenuItem::action("Settings…", ShowPreferences),
                    MenuItem::separator(),
                    MenuItem::action("Quit Sail", Quit),
                ],
                disabled: false,
            }]);

            ui::ask_before_quitting(cx);
            if contexts.is_empty() {
                ui::restore_windows(cx);
            } else {
                ui::open_window(contexts, cx);
            }
            cx.activate(true);
        });
}
