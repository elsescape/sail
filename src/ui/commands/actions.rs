use gpui::{Action, actions};

pub use crate::ui::components::picker::{Cancel, Confirm, SelectNext, SelectPrevious};

actions!(
    workspace,
    [
        Quit,
        ShowCommands,
        NewTab,
        DuplicateTab,
        CloseTab,
        NextTab,
        PreviousTab,
        SwitchContext,
        SwitchResource,
        SwitchNamespace,
        ZoomIn,
        ZoomOut,
        ResetZoom,
    ]
);

actions!(
    session,
    [
        AllNamespaces,
        StartFilter,
        Find,
        FindNext,
        FindPrevious,
        ToggleFolds,
        Refresh,
        SelectFirst,
        SelectLast,
        PageDown,
        PageUp,
        ShowDescribe,
        ShowYaml,
        ShowDecoded,
        ToggleLogs,
        ZoomBottom,
        OpenShell,
        SwitchToShell,
        Delete,
        Kill,
        Restart,
        Scale,
        ToggleWide,
        ToggleExplorer,
        ToggleDetail,
        SortByName,
        SortByAge,
        SortByStatus,
        ReverseSort,
        CopySelection,
        CopyName,
        SelectAll,
        CopyDetail,
    ]
);

/// Switches to the tab at this position.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = workspace, no_json)]
pub struct ActivateTab(pub usize);

/// Opens the resource at this position in the [catalog](crate::k8s::CATALOG).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = session, no_json)]
pub struct OpenCatalogEntry(pub usize);
