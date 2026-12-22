use gpui::{App, QuitMode};
use gpui_platform::application;
use sail::{
    assets::Assets,
    k8s, settings,
    ui::{self, Quit},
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
            k8s::tunnel::set_hosts(settings::jump_hosts(cx));
            ui::apply_theme(cx);
            ui::load_fonts(cx);
            ui::apply_mono(cx);
            update::init(cx);
            ui::bind_keys(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            ui::set_menus(cx);

            ui::ask_before_quitting(cx);
            if contexts.is_empty() {
                ui::restore_windows(cx);
            } else {
                ui::open_window(contexts, cx);
            }
            cx.activate(true);
        });
}
