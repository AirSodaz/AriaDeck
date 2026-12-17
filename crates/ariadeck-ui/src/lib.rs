//! AriaDeck-owned GPUI design system and application components.

pub extern crate gpui_kit as gpui;

pub use gpui_kit::component;
pub use gpui_kit::*;

mod accessibility;
mod actions;
mod app_assets;
mod components;
mod model;
mod shell;
mod theme;
mod version;

pub use accessibility::{prefers_reduced_motion, set_prefers_reduced_motion_override};
pub use ariadeck_i18n::{LanguagePreference, LocaleId, Translator};

pub use actions::init;
pub use actions::{
    ClearSearch, CloseAddDownload, CloseBatchFailures, CloseCoreSetup, CloseEditTask,
    CloseSettings, CloseTaskOptions, CloseTaskOutputName, CloseTaskSpeedLimit,
    ExtendSelectNextTask, ExtendSelectPreviousTask, FocusSearch, MoveTaskDownInQueue,
    MoveTaskToQueueBottom, MoveTaskToQueueTop, MoveTaskUpInQueue, OpenAddDownload, OpenEditTask,
    OpenSettings, OpenTaskDetails, OpenTaskOutputName, OpenTaskSpeedLimit, PauseSelectedTask,
    RemoveSelectedTask, ResumeSelectedTask, RetrySelectedTask, SaveSettings, SelectAllTasks,
    SelectFirstTask, SelectLastTask, SelectNextTask, SelectPageDownTask, SelectPageUpTask,
    SelectPreviousTask, SubmitAddDownload, SubmitEditTask, SubmitTaskOptions, SubmitTaskOutputName,
    SubmitTaskSpeedLimit,
};
pub use app_assets::Assets;
pub use components::{
    Badge, Checkbox, Icon, IconName, IconSize, Kbd, LoadingIndicator, Notification, Progress,
    ProgressCircle, Segment, SegmentedControl, Spinner, StatusIndicator, Switch, Tab, TabBar,
    TabVariant, Tag, TagVariant,
};
pub use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
pub use gpui_kit::component::link::Link;
pub use model::{
    ActivityEntryView, ActivityKindView, AddDownloadAdvancedOptionsView, AddDownloadInputModeView,
    AddDownloadItemResultView, AddDownloadMetadataFileView, AddDownloadMetadataKindView,
    AddDownloadMetadataPreviewItemView, AddDownloadMetadataPreviewOutcomeView,
    AddDownloadMetadataPreviewRequestView, AddDownloadMetadataPreviewResultView,
    AddDownloadMetadataPreviewView, AddDownloadModeView, AddDownloadRequestView,
    AddDownloadResultView, AddDownloadSourceView, BatchCommandOutcomeView,
    BatchTaskCommandRequestView, BatchTaskCommandResultView, BatchTaskCommandView,
    BatchTaskFailureView, BridgeDownloadView, BrowserBridgeSettingsView, CloseBehaviorView,
    ColorSchemeView, CommandOutcomeView, CompletionPowerActionView, ConnectionView,
    CoreCommandOutcomeView, CoreCommandRequestView, CoreCommandResultView, CoreCommandView,
    CoreDiscoveryOriginView, CoreDiscoveryResultView, CoreDownloadOfferView,
    CoreDownloadResultView, CoreInstallStatusView, CoreInstallationView, CoreRegistryView,
    CoreSourceView, DiagnosticExportOutcomeView, DiagnosticExportRequestView,
    DiagnosticExportResultView, DiscoveredCoreView, DomainHeaderPresetView, DownloadCategoryView,
    DownloadProxySettingsView, DownloadRowView, EngineCapabilitiesView, EngineHealthView,
    EngineSessionView, FileAllocationView, FileChecksumProgressView, FileChecksumRequestView,
    FileChecksumResultView, FileConflictPolicyView, FormatOptions, GlobalTaskCommandRequestView,
    GlobalTaskCommandResultView, GlobalTaskCommandView, LanguagePreferenceView,
    MirrorMatchKindView, MirrorRewriteRuleView, MirrorRewriteSettingsView,
    NotificationSettingsView, NotificationVolumeView, OperationErrorView, PlatformCapabilitiesView,
    PlatformSettingsView, PrepareEditTaskRequestView, PrepareEditTaskResultView,
    ProbeDownloadUrlRequestView, ProbeDownloadUrlResultView, ProbedDownloadMetadataView,
    ProfileCatalogView, ProfileEntryView, ProfileKindView, ProfileRpcSecretUpdateView,
    ProxyModeView, ProxyPasswordUpdateView, RelinkEditOutcomeView, RelinkEditTaskRequestView,
    RelinkEditTaskResultView, RequestId, SaveProfileCatalogOutcomeView,
    SaveProfileCatalogRequestView, SaveProfileCatalogResultView, SecretStringView,
    SettingsExportOutcomeView, SettingsExportRequestView, SettingsExportResultView,
    SettingsImportOutcomeView, SettingsImportRequestView, SettingsImportResultView,
    SettingsSaveOutcomeView, SettingsSaveRequestView, SettingsSaveResultView, SettingsView,
    SpeedLimitSettingsView, SpeedSampleView, StoppedHistoryView, SwitchProfileOutcomeView,
    SwitchProfileRequestView, SwitchProfileResultView, TaskCommandRequestView,
    TaskCommandResultView, TaskCommandView, TaskCountsView, TaskDetailsOutcomeView,
    TaskDetailsRequestView, TaskDetailsResultView, TaskDetailsView, TaskEditableStateView,
    TaskErrorView, TaskFileView, TaskIdentity, TaskNameStateExt, TaskNameStateView,
    TaskOpenOutcomeView, TaskOpenRequestView, TaskOpenResultView, TaskOpenTargetView,
    TaskOptionView, TaskPathValidationView, TaskPeerView, TaskServerView, TaskSourceKindExt,
    TaskSourceKindView, TaskStatusView, TaskTrackerView, TaskUriStatusView, TaskUriView,
    TrackerListPresetView, TrackerListRefreshResultView, TrackerListSettingsView,
    TrackerListSourceView, TrackerRefreshNetworkOverrideView, TransferPolicySettingsView,
    TrayStatusView, UpdateOfferView, UpdateStatusView, WorkspaceFilter, WorkspaceFilterExt,
    WorkspaceQuery, WorkspaceSnapshot, WorkspaceSortDirection, WorkspaceSortDirectionExt,
    WorkspaceSortKey, WorkspaceSortKeyExt, active_format_options, format_bytes, format_bytes_with,
    format_eta, format_eta_with, format_percent, format_percent_with, format_rate,
    format_rate_with, format_relative_time, format_relative_time_with, format_share_ratio,
    format_share_ratio_with, format_speed_limit_field, parse_speed_limit_field,
    set_active_format_options,
};
pub use shell::{AppShell, AppShellEvent};
pub use theme::{Theme, ThemeColors, ThemeMode};
pub(crate) use version::app_version;
