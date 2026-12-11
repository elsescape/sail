//! The right pane: describe, YAML or the decoded data of the selected object.

mod view;

use std::time::Duration;

use gpui::{Context, Entity, prelude::*};

use super::text_view::{DEBOUNCE, Syntax, TextView};
use crate::k8s::{Cluster, ObjectRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Describe,
    Yaml,
    /// The decoded data of a secret.
    Decoded,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Describe => "Describe",
            Self::Yaml => "YAML",
            Self::Decoded => "Decoded",
        }
    }
}

pub struct Detail {
    mode: Mode,
    target: Option<(Cluster, ObjectRef)>,
    text: Entity<TextView>,
}

impl Detail {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            mode: Mode::Describe,
            target: None,
            text: cx.new(|_| TextView::new(Syntax::Fields)),
        }
    }

    pub fn text(&self) -> &Entity<TextView> {
        &self.text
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
        if !self.supports(self.mode) || self.mode == Mode::Decoded {
            self.mode = Mode::Describe;
        }
        self.load(DEBOUNCE, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        self.text.update(cx, TextView::clear);
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.supports(mode) {
            self.mode = mode;
            self.load(Duration::ZERO, cx);
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(Duration::ZERO, cx);
    }

    /// The modes that make sense for the object shown.
    pub fn modes(&self) -> &'static [Mode] {
        match &self.target {
            Some((_, object)) if object.resource.is_secret() => {
                &[Mode::Describe, Mode::Yaml, Mode::Decoded]
            }
            _ => &[Mode::Describe, Mode::Yaml],
        }
    }

    /// Whether `mode` makes sense for the object shown.
    pub fn supports(&self, mode: Mode) -> bool {
        self.modes().contains(&mode)
    }

    fn load(&mut self, delay: Duration, cx: &mut Context<Self>) {
        cx.notify();
        let Some((cluster, object)) = self.target.clone() else {
            return;
        };
        let mode = self.mode;
        let fetch = async move {
            match mode {
                Mode::Describe => cluster.describe(&object).await,
                Mode::Yaml => cluster.yaml(&object).await,
                Mode::Decoded => cluster.decode_secret(&object).await,
            }
        };
        self.text.update(cx, |text, cx| text.load(delay, fetch, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn ignores_modes_that_do_not_apply(cx: &mut TestAppContext) {
        let detail = cx.new(Detail::new);
        detail.update(cx, |detail, cx| {
            detail.set_mode(Mode::Decoded, cx);
            assert_eq!(detail.mode, Mode::Describe);
        });
    }
}
