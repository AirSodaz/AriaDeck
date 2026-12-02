//! Add-download dialog child entity and `AppShell` coordination.

mod render;
mod shell_ops;

use ariadeck_i18n::FluentValue;

use super::*;

fn fluent_number(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn metadata_selection_state(preview: &AddDownloadMetadataPreviewView) -> Toggled {
    if preview.selected_file_indices.is_empty() {
        Toggled::False
    } else if preview.selected_file_indices.len() == preview.files.len() {
        Toggled::True
    } else {
        Toggled::Mixed
    }
}

struct MetadataPreviewRowContext<'a> {
    preview_index: usize,
    preview_key: &'a str,
    position: usize,
    active_file_count: usize,
    selected: bool,
    pending: bool,
    colors: crate::ThemeColors,
}

fn filename_hint_for_add(
    sources: &[AddDownloadSourceView],
    metadata_name: Option<&str>,
) -> Option<String> {
    if let Some(name) = metadata_name.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(name.to_owned());
    }
    sources.iter().find_map(|source| match source {
        AddDownloadSourceView::Uri { uri, .. } => ariadeck_domain::filename_hint_from_source(uri),
        AddDownloadSourceView::MetadataFile { path, .. } => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
    })
}

fn resolve_add_category_id(
    categories: &[crate::DownloadCategoryView],
    manual: Option<&str>,
    filename_hint: Option<&str>,
) -> Option<String> {
    if let Some(id) = manual.map(str::trim).filter(|s| !s.is_empty())
        && categories.iter().any(|c| c.id == id)
    {
        return Some(id.to_owned());
    }
    let pairs: Vec<(String, bool, Vec<String>)> = categories
        .iter()
        .map(|c| {
            let extensions = c
                .extensions
                .split(|ch: char| ch == ',' || ch == ';' || ch == '|' || ch.is_whitespace())
                .filter_map(ariadeck_domain::normalize_extension)
                .collect::<Vec<_>>();
            (c.id.clone(), c.is_fallback, extensions)
        })
        .collect();
    let id = ariadeck_domain::resolve_category_id(
        pairs.iter().map(|(id, is_fallback, extensions)| {
            (id.as_str(), *is_fallback, extensions.as_slice())
        }),
        filename_hint,
    )?;
    Some(id.to_owned())
}

fn category_directory(
    categories: &[crate::DownloadCategoryView],
    category_id: Option<&str>,
    fallback_dir: &str,
) -> Option<String> {
    if let Some(id) = category_id
        && let Some(dir) = categories
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.directory.clone())
            .filter(|d| !d.is_empty())
    {
        return Some(dir);
    }
    categories
        .iter()
        .find(|c| c.is_fallback)
        .map(|c| c.directory.clone())
        .filter(|d| !d.is_empty())
        .or_else(|| (!fallback_dir.is_empty()).then(|| fallback_dir.to_owned()))
}

pub(in crate::shell) enum AddDownloadDialogEvent {
    LinksInputHeightChanged(f32),
    MetadataPathsChosen(Vec<PathBuf>),
    ProbeRequested {
        url: String,
        referer: String,
        user_agent: String,
        headers: String,
    },
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct AutoAppliedPresetValues {
    referer: String,
    user_agent: String,
    headers: String,
}

pub(in crate::shell) struct PendingUrlProbe {
    pub(in crate::shell) request_id: RequestId,
    pub(in crate::shell) url: String,
}

pub(in crate::shell) struct AddDownloadDialogView {
    theme: Theme,
    translator: Translator,
    categories: Vec<crate::DownloadCategoryView>,
    download_directory: String,
    header_presets: Vec<DomainHeaderPresetView>,
    mirror_rules: MirrorRewriteSettingsView,
    auto_probe_on_add: bool,
    pub(in crate::shell) add_input: Entity<TextareaState>,
    pub(in crate::shell) add_inputs: AddInputs,
    pub(in crate::shell) input_mode: AddDownloadInputModeView,
    pub(in crate::shell) mode: AddDownloadModeView,
    pub(in crate::shell) file_conflict: FileConflictPolicyView,
    pub(in crate::shell) category_id: Option<String>,
    pub(in crate::shell) advanced_open: bool,
    pub(in crate::shell) from_bridge: bool,
    pub(in crate::shell) use_mirror_rewrite: bool,
    pub(in crate::shell) metadata_files: Vec<AddDownloadMetadataPreviewView>,
    pub(in crate::shell) active_metadata_file: Option<usize>,
    pub(in crate::shell) preview_pending: Option<PendingMetadataPreview>,
    pub(in crate::shell) probe_pending: Option<PendingUrlProbe>,
    pub(in crate::shell) probe_result: Option<(String, ProbedDownloadMetadataView)>,
    pub(in crate::shell) probe_error: Option<OperationErrorView>,
    pub(in crate::shell) pending: Option<PendingAddDownload>,
    pub(in crate::shell) error: Option<OperationErrorView>,
    pub(in crate::shell) results: Vec<AddDownloadItemResultView>,
    pub(in crate::shell) links_input_height: f32,
    auto_applied_preset: AutoAppliedPresetValues,
    last_auto_probed_url: Option<String>,
    auto_probe_seq: u64,
    resize_drag_origin: Option<(Pixels, f32)>,
    metadata_file_scroll: UniformListScrollHandle,
    metadata_source_scroll: ScrollHandle,
    results_scroll: ScrollHandle,
    _input_subs: Vec<Subscription>,
}

pub(in crate::shell) struct AddDownloadDialogContext {
    pub(in crate::shell) theme: Theme,
    pub(in crate::shell) translator: Translator,
    pub(in crate::shell) categories: Vec<crate::DownloadCategoryView>,
    pub(in crate::shell) download_directory: String,
    pub(in crate::shell) header_presets: Vec<DomainHeaderPresetView>,
    pub(in crate::shell) mirror_rules: MirrorRewriteSettingsView,
    pub(in crate::shell) auto_probe_on_add: bool,
}

impl gpui::EventEmitter<AddDownloadDialogEvent> for AddDownloadDialogView {}

impl AddDownloadDialogView {
    pub(in crate::shell) fn new(
        dialog_context: AddDownloadDialogContext,
        links_input_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let AddDownloadDialogContext {
            theme,
            translator,
            categories,
            download_directory,
            header_presets,
            mirror_rules,
            auto_probe_on_add,
        } = dialog_context;
        let add_placeholder = translator.t("dialog-add-url-placeholder");
        let add_input = cx.new(|cx| TextareaState::new(window, cx).placeholder(add_placeholder));
        let add_referer_input = make_input("https://example.test/page".into(), false, window, cx);
        let add_user_agent_input = make_input(
            translator.t("dialog-add-user-agent-placeholder").into(),
            false,
            window,
            cx,
        );
        let add_headers_input = make_input(
            translator.t("dialog-add-headers-placeholder").into(),
            false,
            window,
            cx,
        );
        let add_cookie_input = make_input("session=…".into(), true, window, cx);
        let add_http_user_input = make_input(
            translator.t("dialog-add-http-username-placeholder").into(),
            false,
            window,
            cx,
        );
        let add_http_passwd_input = make_input(
            translator.t("dialog-add-http-password-placeholder").into(),
            true,
            window,
            cx,
        );
        let add_checksum_input = make_input("sha-256=…".into(), false, window, cx);

        let mut input_subs = Vec::with_capacity(8);
        input_subs.push(cx.subscribe_in(
            &add_input,
            window,
            |this: &mut Self, _input, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event
                    && this.pending.is_none()
                {
                    this.error = None;
                    this.results.clear();
                    this.on_links_text_changed(window, cx);
                    cx.notify();
                }
            },
        ));
        for input in [
            &add_referer_input,
            &add_user_agent_input,
            &add_headers_input,
            &add_cookie_input,
            &add_http_user_input,
            &add_http_passwd_input,
            &add_checksum_input,
        ] {
            input_subs.push(cx.subscribe(
                input,
                |this: &mut Self, _input, event: &InputEvent, cx| {
                    if let InputEvent::Change = event
                        && this.pending.is_none()
                        && this.error.take().is_some()
                    {
                        cx.notify();
                    }
                },
            ));
        }

        Self {
            theme,
            translator,
            categories,
            download_directory,
            header_presets,
            mirror_rules,
            auto_probe_on_add,
            add_input,
            add_inputs: AddInputs {
                referer: add_referer_input,
                user_agent: add_user_agent_input,
                headers: add_headers_input,
                cookie: add_cookie_input,
                http_user: add_http_user_input,
                http_passwd: add_http_passwd_input,
                checksum: add_checksum_input,
            },
            input_mode: AddDownloadInputModeView::Links,
            mode: AddDownloadModeView::SeparateTasks,
            file_conflict: FileConflictPolicyView::AutoRename,
            category_id: None, // None = auto-route by extension (D-042)
            advanced_open: false,
            from_bridge: false,
            use_mirror_rewrite: true,
            metadata_files: Vec::new(),
            active_metadata_file: None,
            preview_pending: None,
            probe_pending: None,
            probe_result: None,
            probe_error: None,
            pending: None,
            error: None,
            results: Vec::new(),
            links_input_height,
            auto_applied_preset: AutoAppliedPresetValues::default(),
            last_auto_probed_url: None,
            auto_probe_seq: 0,
            resize_drag_origin: None,
            metadata_file_scroll: UniformListScrollHandle::new(),
            metadata_source_scroll: ScrollHandle::new(),
            results_scroll: ScrollHandle::new(),
            _input_subs: input_subs,
        }
    }

    pub(in crate::shell) fn sync_context(
        &mut self,
        dialog_context: AddDownloadDialogContext,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.theme = dialog_context.theme;
        self.translator = dialog_context.translator;
        self.categories = dialog_context.categories;
        self.download_directory = dialog_context.download_directory;
        self.header_presets = dialog_context.header_presets;
        self.mirror_rules = dialog_context.mirror_rules;
        self.auto_probe_on_add = dialog_context.auto_probe_on_add;
        if let Some(category_id) = self.category_id.as_deref()
            && !self.categories.iter().any(|c| c.id == category_id)
        {
            self.category_id = None;
        }
        if let Some(window) = window {
            self.refresh_placeholders(window, cx);
        }
        cx.notify();
    }

    pub(in crate::shell) fn refresh_placeholders(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let add_placeholder = self.t("dialog-add-url-placeholder");
        self.add_input.update(cx, |input, cx| {
            input.set_placeholder(add_placeholder, window, cx);
        });
        for (entity, key) in [
            (
                &self.add_inputs.user_agent,
                "dialog-add-user-agent-placeholder",
            ),
            (&self.add_inputs.headers, "dialog-add-headers-placeholder"),
            (
                &self.add_inputs.http_user,
                "dialog-add-http-username-placeholder",
            ),
            (
                &self.add_inputs.http_passwd,
                "dialog-add-http-password-placeholder",
            ),
        ] {
            let text = self.t(key);
            entity.update(cx, |input, cx| input.set_placeholder(text, window, cx));
        }
    }

    pub(in crate::shell) fn is_busy(&self) -> bool {
        self.pending.is_some() || self.preview_pending.is_some()
    }

    fn single_http_uri_from_sources(&self, sources: &[AddDownloadSourceView]) -> Option<String> {
        if self.input_mode != AddDownloadInputModeView::Links || sources.len() != 1 {
            return None;
        }
        let AddDownloadSourceView::Uri { uri, .. } = &sources[0] else {
            return None;
        };
        let lower = uri.trim().to_ascii_lowercase();
        (lower.starts_with("http://") || lower.starts_with("https://"))
            .then(|| uri.trim().to_owned())
    }

    fn effective_single_probe_uri(&self, sources: &[AddDownloadSourceView]) -> Option<String> {
        let single = self.single_http_uri_from_sources(sources)?;
        if self.use_mirror_rewrite
            && let Some(rewritten) = self.matched_mirror_for_uri(&single)
            && rewritten.was_rewritten()
        {
            return Some(rewritten.rewritten);
        }
        Some(single)
    }

    pub(in crate::shell) fn matched_preset_for_sources(
        &self,
        sources: &[AddDownloadSourceView],
    ) -> Option<ariadeck_domain::MatchedHeaderPreset> {
        let presets = to_domain_header_presets(&self.header_presets);
        if presets.is_empty() {
            return None;
        }
        let mut matched: Option<ariadeck_domain::MatchedHeaderPreset> = None;
        for source in sources {
            let AddDownloadSourceView::Uri { uri, .. } = source else {
                continue;
            };
            let current = ariadeck_domain::match_header_presets(uri, &presets)?;
            if let Some(existing) = &matched {
                if existing != &current {
                    return None;
                }
            } else {
                matched = Some(current);
            }
        }
        matched
    }

    pub(in crate::shell) fn matched_mirror_for_uri(
        &self,
        uri: &str,
    ) -> Option<ariadeck_domain::MirrorRewriteResult> {
        let rules = to_domain_mirror_rules(&self.mirror_rules);
        if rules.is_empty() {
            return None;
        }
        let res = ariadeck_domain::rewrite_uri_with_rules(uri, &rules);
        res.was_rewritten().then_some(res)
    }

    fn probed_metadata_for_sources(
        &self,
        sources: &[AddDownloadSourceView],
    ) -> Option<&ProbedDownloadMetadataView> {
        let effective = self.effective_single_probe_uri(sources)?;
        let (probed_url, meta) = self.probe_result.as_ref()?;
        (probed_url == &effective).then_some(meta)
    }

    pub(in crate::shell) fn apply_matched_preset_to_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sources = parse_add_download_sources(self.add_input.read(cx).value().as_ref());
        let matched = self.matched_preset_for_sources(&sources);
        let next_referer = matched
            .as_ref()
            .and_then(|m| m.referer.clone())
            .unwrap_or_default();
        let next_ua = matched
            .as_ref()
            .and_then(|m| m.user_agent.clone())
            .unwrap_or_default();
        let next_headers = matched
            .as_ref()
            .map(|m| m.headers.join("\n"))
            .unwrap_or_default();

        let cur_ref = self.add_inputs.referer.read(cx).value().to_string();
        if cur_ref.trim().is_empty() || cur_ref == self.auto_applied_preset.referer {
            self.add_inputs.referer.update(cx, |input, cx| {
                input.set_value(next_referer.clone(), window, cx)
            });
            self.auto_applied_preset.referer = next_referer;
        }
        let cur_ua = self.add_inputs.user_agent.read(cx).value().to_string();
        if cur_ua.trim().is_empty() || cur_ua == self.auto_applied_preset.user_agent {
            self.add_inputs
                .user_agent
                .update(cx, |input, cx| input.set_value(next_ua.clone(), window, cx));
            self.auto_applied_preset.user_agent = next_ua;
        }
        let cur_headers = self.add_inputs.headers.read(cx).value().to_string();
        if cur_headers.trim().is_empty() || cur_headers == self.auto_applied_preset.headers {
            self.add_inputs.headers.update(cx, |input, cx| {
                input.set_value(next_headers.clone(), window, cx)
            });
            self.auto_applied_preset.headers = next_headers;
        }
    }

    fn on_links_text_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sources = parse_add_download_sources(self.add_input.read(cx).value().as_ref());
        let effective = self.effective_single_probe_uri(&sources);
        if self
            .probe_result
            .as_ref()
            .is_some_and(|(url, _)| effective.as_ref() != Some(url))
        {
            self.probe_result = None;
        }
        if self
            .probe_pending
            .as_ref()
            .is_some_and(|pending| effective.as_ref() != Some(&pending.url))
        {
            self.probe_pending = None;
        }
        self.probe_error = None;
        self.apply_matched_preset_to_inputs(window, cx);

        if self.auto_probe_on_add
            && let Some(url) = effective
            && self.last_auto_probed_url.as_ref() != Some(&url)
        {
            self.auto_probe_seq = self.auto_probe_seq.saturating_add(1);
            let seq = self.auto_probe_seq;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                this.update(cx, |this, cx| {
                    if this.auto_probe_seq == seq
                        && this.auto_probe_on_add
                        && !this.is_busy()
                        && this.probe_pending.is_none()
                    {
                        let sources =
                            parse_add_download_sources(this.add_input.read(cx).value().as_ref());
                        if this.effective_single_probe_uri(&sources).as_ref() == Some(&url) {
                            this.last_auto_probed_url = Some(url.clone());
                            this.trigger_probe(cx);
                        }
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    pub(in crate::shell) fn trigger_probe(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let sources = parse_add_download_sources(self.add_input.read(cx).value().as_ref());
        let Some(url) = self.effective_single_probe_uri(&sources) else {
            return;
        };
        let referer = self.add_inputs.referer.read(cx).value().trim().to_owned();
        let user_agent = self
            .add_inputs
            .user_agent
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let headers = self.add_inputs.headers.read(cx).value().to_string();
        self.probe_error = None;
        self.last_auto_probed_url = Some(url.clone());
        cx.emit(AddDownloadDialogEvent::ProbeRequested {
            url,
            referer,
            user_agent,
            headers,
        });
        cx.notify();
    }

    pub(in crate::shell) fn toggle_mirror_rewrite(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.use_mirror_rewrite = !self.use_mirror_rewrite;
        self.probe_result = None;
        self.probe_error = None;
        cx.notify();
    }

    pub(in crate::shell) fn dialog_width(&self) -> f32 {
        if self.input_mode == AddDownloadInputModeView::MetadataFiles {
            720.0
        } else {
            600.0
        }
    }

    pub(in crate::shell) fn collect_advanced_options(
        &self,
        cx: &App,
    ) -> AddDownloadAdvancedOptionsView {
        let cookie = self.add_inputs.cookie.read(cx).value().trim().to_owned();
        let http_passwd = self.add_inputs.http_passwd.read(cx).value().to_string();
        AddDownloadAdvancedOptionsView {
            referer: self.add_inputs.referer.read(cx).value().trim().to_owned(),
            user_agent: self
                .add_inputs
                .user_agent
                .read(cx)
                .value()
                .trim()
                .to_owned(),
            headers: self.add_inputs.headers.read(cx).value().to_string(),
            cookie: (!cookie.is_empty()).then(|| SecretStringView::new(cookie)),
            http_user: self.add_inputs.http_user.read(cx).value().trim().to_owned(),
            http_passwd: (!http_passwd.is_empty()).then(|| SecretStringView::new(http_passwd)),
            checksum: self.add_inputs.checksum.read(cx).value().trim().to_owned(),
        }
    }

    pub(in crate::shell) fn set_mode(&mut self, mode: AddDownloadModeView, cx: &mut Context<Self>) {
        if self.is_busy() || self.mode == mode {
            return;
        }
        self.mode = mode;
        self.error = None;
        self.results.clear();
        cx.notify();
    }

    pub(in crate::shell) fn set_input_mode(
        &mut self,
        mode: AddDownloadInputModeView,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() || self.input_mode == mode {
            return;
        }
        self.input_mode = mode;
        self.error = None;
        self.results.clear();
        cx.notify();
    }

    pub(in crate::shell) fn set_file_conflict_policy(
        &mut self,
        policy: FileConflictPolicyView,
        cx: &mut Context<Self>,
    ) {
        if self.pending.is_some() || self.file_conflict == policy {
            return;
        }
        self.file_conflict = policy;
        self.error = None;
        self.results.clear();
        cx.notify();
    }

    pub(in crate::shell) fn set_category(
        &mut self,
        category_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.category_id = category_id;
        cx.notify();
    }

    pub(in crate::shell) fn toggle_advanced(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.advanced_open = !self.advanced_open;
        cx.notify();
    }

    pub(in crate::shell) fn set_error(&mut self, summary: String, cx: &mut Context<Self>) {
        self.error = Some(OperationErrorView {
            code: "filesystem.operation_failed".into(),
            summary,
            retryable: true,
        });
        cx.notify();
    }

    pub(in crate::shell) fn remove_metadata_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.is_busy() || index >= self.metadata_files.len() {
            return;
        }
        self.metadata_files.remove(index);
        self.active_metadata_file = if self.metadata_files.is_empty() {
            None
        } else {
            Some(
                self.active_metadata_file
                    .unwrap_or_default()
                    .min(self.metadata_files.len() - 1),
            )
        };
        self.error = None;
        self.results.clear();
        cx.notify();
    }

    pub(in crate::shell) fn select_metadata_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.is_busy()
            && index < self.metadata_files.len()
            && self.active_metadata_file != Some(index)
        {
            self.active_metadata_file = Some(index);
            cx.notify();
        }
    }

    pub(in crate::shell) fn toggle_metadata_file_entry(
        &mut self,
        preview_index: usize,
        file_index: u32,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        let Some(preview) = self.metadata_files.get_mut(preview_index) else {
            return;
        };
        match preview.selected_file_indices.binary_search(&file_index) {
            Ok(position) => {
                preview.selected_file_indices.remove(position);
            }
            Err(position) if preview.files.iter().any(|file| file.index == file_index) => {
                preview.selected_file_indices.insert(position, file_index);
            }
            Err(_) => return,
        }
        self.error = None;
        self.results.clear();
        cx.notify();
    }

    pub(in crate::shell) fn toggle_all_metadata_file_entries(
        &mut self,
        preview_index: usize,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        let Some(preview) = self.metadata_files.get_mut(preview_index) else {
            return;
        };
        if preview.selected_file_indices.len() == preview.files.len() {
            preview.selected_file_indices.clear();
        } else {
            preview.selected_file_indices = preview.files.iter().map(|file| file.index).collect();
        }
        self.error = None;
        self.results.clear();
        cx.notify();
    }

    fn choose_metadata_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(self.t("dialog-add-choose-metadata").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let selected = selected.await;
            let _ = this.update_in(cx, |this, _window, cx| match selected {
                Ok(Ok(Some(paths))) => {
                    cx.emit(AddDownloadDialogEvent::MetadataPathsChosen(paths));
                }
                Ok(Ok(None)) => {}
                Ok(Err(error)) => {
                    this.set_error(format!("File picker failed: {error}"), cx);
                }
                Err(error) => {
                    this.set_error(format!("File picker closed unexpectedly: {error}"), cx);
                }
            });
        })
        .detach();
    }

    fn t(&self, id: &str) -> String {
        self.translator.t(id)
    }

    fn t_args(&self, id: &str, args: &[(&str, FluentValue<'_>)]) -> String {
        let mut fluent_args = FluentArgs::new();
        for (key, value) in args {
            fluent_args.set(*key, value.clone());
        }
        self.translator.t_args(id, Some(&fluent_args))
    }

    fn t_count(&self, id: &str, n: u64) -> String {
        self.translator.t_count(id, n)
    }

    fn te(&self, error: &OperationErrorView) -> String {
        error.localized_summary(&self.translator)
    }
}
