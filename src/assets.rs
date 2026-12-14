//! Files compiled into the binary.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub struct Assets;

/// The fonts that come with Sail, in every style that it draws text in.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    macro_rules! fonts {
        ($($file:literal)*) => {
            vec![$(Cow::Borrowed(&include_bytes!(concat!("../assets/fonts/", $file))[..]),)*]
        };
    }
    fonts! {
        "JetBrainsMonoNL-Regular.ttf"
        "JetBrainsMonoNL-Bold.ttf"
        "JetBrainsMonoNL-Italic.ttf"
        "JetBrainsMonoNL-BoldItalic.ttf"
        "SourceCodePro-Regular.ttf"
        "SourceCodePro-Bold.ttf"
        "SourceCodePro-It.ttf"
        "SourceCodePro-BoldIt.ttf"
    }
}

macro_rules! icons {
    ($($variant:ident $name:literal)*) => {
        /// An icon from [Lucide](https://lucide.dev).
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon {
            $($variant,)*
        }

        impl Icon {
            pub fn path(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!("icons/", $name, ".svg"),)*
                }
            }
        }

        const ICONS: &[(&str, &[u8])] = &[
            $((
                concat!("icons/", $name, ".svg"),
                include_bytes!(concat!("../assets/icons/", $name, ".svg")),
            ),)*
        ];
    };
}

icons! {
    Alert "circle-alert"
    Download "download"
    App "app-window"
    Bell "bell"
    Box "box"
    Cable "cable"
    Calendar "calendar-clock"
    Check "check"
    ChevronDown "chevron-down"
    ChevronRight "chevron-right"
    ChevronUp "chevron-up"
    Close "x"
    Code "file-code"
    Config "file-cog"
    Container "container"
    Copy "copy"
    Cylinder "cylinder"
    Database "database"
    Edit "pencil"
    ExternalLink "external-link"
    Fold "fold-vertical"
    Folder "folder"
    Gauge "gauge"
    GitBranch "git-branch"
    Globe "globe"
    HardDrive "hard-drive"
    History "history"
    Info "info"
    Key "key-round"
    Keyboard "keyboard"
    Grid "layout-grid"
    Layers "layers"
    Loader "loader-circle"
    Lock "lock"
    LockOpen "lock-open"
    Logs "scroll-text"
    Maximize "maximize-2"
    Minimize "minimize-2"
    Network "network"
    Package "package"
    PanelLeft "panel-left"
    PanelRight "panel-right"
    Refresh "refresh-cw"
    Play "play"
    Plus "plus"
    Puzzle "puzzle"
    Replicas "copy-plus"
    Restart "rotate-cw"
    Sailboat "sailboat"
    Search "search"
    Server "server"
    Settings "settings"
    Split "split"
    Terminal "terminal"
    Trash "trash-2"
    Unfold "unfold-vertical"
    User "user-round"
    Wheel "ship-wheel"
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let icon = ICONS.iter().find(|(name, _)| *name == path);
        Ok(icon.map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_icons_by_path() {
        assert!(Assets.load(Icon::Box.path()).unwrap().is_some());
        assert!(Assets.load("icons/missing.svg").unwrap().is_none());
    }
}
