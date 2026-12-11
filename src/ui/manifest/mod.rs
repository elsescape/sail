//! The YAML of the selected object, the decoded data of a secret, or an editor.

mod editor;
mod view;

use std::time::Duration;

use gpui::{Context, Entity, prelude::*};

use self::editor::Editor;
use super::text_view::{DEBOUNCE, Syntax, TextView};
use crate::{
    assets::Icon,
    k8s::{Cluster, ObjectRef, Resource},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Yaml,
    /// The decoded data of a secret.
    Decoded,
}

impl Mode {
    /// The modes that make sense for `resource`.
    pub fn of(resource: &Resource) -> &'static [Self] {
        if resource.is_secret() {
            &[Self::Yaml, Self::Decoded]
        } else {
            &[Self::Yaml]
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Yaml => "YAML",
            Self::Decoded => "Decoded",
        }
    }

    pub fn keys(self) -> &'static str {
        match self {
            Self::Yaml => "y",
            Self::Decoded => "x",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Yaml => Icon::Code,
            Self::Decoded => Icon::Key,
        }
    }
}

pub struct Manifest {
    mode: Mode,
    target: Option<(Cluster, ObjectRef)>,
    text: Entity<TextView>,
    /// Covers the text.
    editor: Option<Editor>,
}

impl Manifest {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            mode: Mode::Yaml,
            target: None,
            text: cx.new(|_| TextView::new(Syntax::Fields)),
            editor: None,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The text on screen.
    pub fn text(&self) -> &Entity<TextView> {
        self.editor
            .as_ref()
            .map_or(&self.text, |editor| &editor.text)
    }

    /// Shows `object`, unless it is already shown.
    pub fn show_object(&mut self, cluster: Cluster, object: ObjectRef, cx: &mut Context<Self>) {
        if self
            .target
            .as_ref()
            .is_some_and(|(_, shown)| *shown == object)
        {
            return;
        }
        self.target = Some((cluster, object));
        // Secret values only appear when asked for, not by moving through a list.
        self.mode = Mode::Yaml;
        self.load(DEBOUNCE, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        self.mode = Mode::Yaml;
        self.text.update(cx, TextView::clear);
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        let applies = self
            .target
            .as_ref()
            .is_some_and(|(_, object)| Mode::of(&object.resource).contains(&mode));
        if applies && self.mode != mode {
            self.mode = mode;
            self.load(Duration::ZERO, cx);
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(Duration::ZERO, cx);
    }

    fn load(&mut self, delay: Duration, cx: &mut Context<Self>) {
        cx.notify();
        let Some((cluster, object)) = self.target.clone() else {
            return;
        };
        let mode = self.mode;
        let fetch = async move {
            match mode {
                Mode::Yaml => cluster.yaml(&object).await,
                Mode::Decoded => cluster.decode_secret(&object).await,
            }
        };
        self.text.update(cx, |text, cx| {
            text.set_numbered(mode == Mode::Yaml);
            text.load(delay, fetch, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn ignores_modes_that_do_not_apply(cx: &mut TestAppContext) {
        let manifest = cx.new(Manifest::new);
        manifest.update(cx, |manifest, cx| {
            manifest.set_mode(Mode::Decoded, cx);
            assert_eq!(manifest.mode, Mode::Yaml);
        });
    }
}
