use gpui::{Action, actions};

pub use crate::ui::components::picker::{Cancel, Confirm, SelectNext, SelectPrevious};

actions!(
    workspace,
    [
        Quit,
        ShowCommands,
        ShowShortcuts,
        ShowPreferences,
        NewTab,
        DuplicateTab,
        CloseTab,
        NextTab,
        PreviousTab,
        SwitchContext,
        SwitchResource,
        SwitchNamespace,
        ConnectThrough,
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
        ToggleFaults,
        DetachTab,
        AttachTab,
        MergeWindows,
        ToggleMark,
        MarkRange,
        ClearMarks,
        SortByCpu,
        SortByMemory,
        Cordon,
        Uncordon,
        Drain,
        Trigger,
        Suspend,
        NextView,
        PreviousView,
        LastView,
        JumpToOwner,
        ShowNode,
        ShowReplicaSets,
        WarpToNamespace,
        UseNamespace,
        ToggleReadOnly,
        ShowForwards,
        ToggleTimestamps,
        ToggleWrap,
        TogglePreviousLogs,
        CopyNamespace,
        Attach,
        EditObject,
        SaveEdit,
        CloseEditor,
        Refresh,
        SelectFirst,
        SelectLast,
        PageDown,
        PageUp,
        ShowDescribe,
        ShowEvents,
        ToggleYaml,
        ToggleDecoded,
        ToggleLogs,
        ZoomPane,
        OpenShell,
        OpenTerminal,
        ForwardPort,
        SwitchToShell,
        Delete,
        Kill,
        Restart,
        Rollback,
        SyncApp,
        RefreshApp,
        HardRefreshApp,
        Scale,
        ToggleWide,
        ToggleExplorer,
        ToggleDetail,
        ToggleBottom,
        SortByName,
        SortByAge,
        SortByStatus,
        SortByNamespace,
        SortByReady,
        SortByRestarts,
        SortByIp,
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

/// Switches to the namespace at this position among those used before.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = session, no_json)]
pub struct OpenFavoriteNamespace(pub usize);

/// Shows logs of the [range](crate::k8s::LogRange) at this position.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = session, no_json)]
pub struct ShowLogRange(pub usize);
