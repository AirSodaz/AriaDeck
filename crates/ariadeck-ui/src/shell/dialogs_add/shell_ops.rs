//! `AppShell` coordination for the Add Download dialog.

use super::*;

impl AppShell {
    pub(in crate::shell) fn add_dialog_context(&self) -> AddDownloadDialogContext {
        AddDownloadDialogContext {
            theme: self.theme,
            translator: self.translator.clone(),
            categories: self.settings.categories.clone(),
            download_directory: self.settings.download_directory.clone(),
            header_presets: self.settings.header_presets.clone(),
            mirror_rules: self.settings.mirror_rules.clone(),
            auto_probe_on_add: self.settings.auto_probe_on_add,
        }
    }

    pub(in crate::shell) fn add_dialog_view(&self) -> Option<&Entity<AddDownloadDialogView>> {
        match &self.active_modal {
            Some(ActiveModal::AddDownload { view, .. }) => Some(view),
            _ => None,
        }
    }

    pub(in crate::shell) fn set_add_dialog_busy(&mut self, cx: &App) {
        if let Some(ActiveModal::AddDownload { view, busy, .. }) = &mut self.active_modal {
            *busy = view.read(cx).is_busy();
        }
    }

    pub(crate) fn open_add_download(
        &mut self,
        _: &OpenAddDownload,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_settings_page();
        self.active_status_popover = None;
        if let Some(view) = self.add_dialog_view().cloned() {
            let focus = view.read(cx).add_input.focus_handle(cx);
            window.focus(&focus, cx);
            return;
        }
        if self.active_modal.is_some()
            || self.pending_task_command.is_some()
            || self.pending_batch_command.is_some()
        {
            return;
        }
        if !self.snapshot.commands_available() {
            self.show_notice(self.t("notice-connect-before-add"), true, cx);
            return;
        }

        let dialog_context = self.add_dialog_context();
        let links_input_height = self.links_input_height;
        let view =
            cx.new(|cx| AddDownloadDialogView::new(dialog_context, links_input_height, window, cx));
        let sub = cx.subscribe_in(
            &view,
            window,
            |this, _view, event, window, cx| match event {
                AddDownloadDialogEvent::LinksInputHeightChanged(height) => {
                    this.links_input_height = *height;
                }
                AddDownloadDialogEvent::MetadataPathsChosen(paths) => {
                    let _ = this.open_metadata_paths(paths.clone(), window, cx);
                }
                AddDownloadDialogEvent::ProbeRequested {
                    url,
                    referer,
                    user_agent,
                    headers,
                } => {
                    this.request_add_url_probe(
                        url.clone(),
                        referer.clone(),
                        user_agent.clone(),
                        headers.clone(),
                        cx,
                    );
                }
            },
        );
        self.active_modal = Some(ActiveModal::AddDownload {
            view: view.clone(),
            busy: false,
            _sub: sub,
        });
        self.sync_kit_modals(window, cx);
        cx.notify();
        if !has_kit_root(window) {
            cx.defer_in(window, move |this, window, cx| {
                if let Some(active) = this.add_dialog_view()
                    && active == &view
                    && active.read(cx).input_mode == AddDownloadInputModeView::Links
                {
                    let focus = active.read(cx).add_input.focus_handle(cx);
                    window.focus(&focus, cx);
                }
            });
        }
    }

    pub(crate) fn close_add_download_action(
        &mut self,
        _: &CloseAddDownload,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_add_download(window, cx);
    }

    pub(crate) fn close_add_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.add_dialog_view() else {
            return;
        };
        if view.read(cx).is_busy() {
            return;
        }
        self.links_input_height = view.read(cx).links_input_height;
        self.active_modal = None;
        self.sync_kit_modals(window, cx);
        if !has_kit_root(window) {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    pub(crate) fn submit_add_download_action(
        &mut self,
        _: &SubmitAddDownload,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.submit_add_download(cx);
    }

    pub(crate) fn submit_add_download(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.add_dialog_view().cloned() else {
            return;
        };
        if view.read(cx).is_busy() {
            return;
        }
        let (
            input_mode,
            mode,
            file_conflict,
            manual_category_id,
            from_bridge,
            sources,
            metadata_name,
            required_bytes,
            advanced,
        ) = {
            let dialog = view.read(cx);
            let sources = match dialog.input_mode {
                AddDownloadInputModeView::Links => {
                    parse_add_download_sources(dialog.add_input.read(cx).value().as_ref())
                }
                AddDownloadInputModeView::MetadataFiles => dialog
                    .metadata_files
                    .iter()
                    .map(|preview| AddDownloadSourceView::MetadataFile {
                        path: preview.path.clone(),
                        kind: preview.kind,
                        content_sha256: preview.content_sha256.clone(),
                        info_hash: preview.info_hash.clone(),
                        selected_file_indices: preview.selected_file_indices.clone(),
                    })
                    .collect(),
            };
            if sources.is_empty() {
                let summary = match dialog.input_mode {
                    AddDownloadInputModeView::Links => self.t("notice-enter-url"),
                    AddDownloadInputModeView::MetadataFiles => self.t("notice-choose-metadata"),
                };
                view.update(cx, |dialog, cx| {
                    dialog.error = Some(OperationErrorView {
                        code: "validation.invalid_request".into(),
                        summary,
                        retryable: false,
                    });
                    cx.notify();
                });
                cx.notify();
                return;
            }
            if let Some(preview) = dialog
                .metadata_files
                .iter()
                .find(|preview| preview.selected_file_indices.is_empty())
            {
                let summary = format!("Select at least one file from {}.", preview.path.display());
                view.update(cx, |dialog, cx| {
                    dialog.error = Some(OperationErrorView {
                        code: "validation.invalid_request".into(),
                        summary,
                        retryable: false,
                    });
                    cx.notify();
                });
                cx.notify();
                return;
            }
            let required_bytes = if dialog.input_mode == AddDownloadInputModeView::MetadataFiles {
                match selected_metadata_known_bytes(&dialog.metadata_files) {
                    Some(bytes) => Some(bytes),
                    None => {
                        view.update(cx, |dialog, cx| {
                            dialog.error = Some(OperationErrorView {
                                code: "validation.invalid_request".into(),
                                summary: "Selected metadata file sizes exceed the supported range."
                                    .into(),
                                retryable: false,
                            });
                            cx.notify();
                        });
                        cx.notify();
                        return;
                    }
                }
            } else {
                dialog
                    .probed_metadata_for_sources(&sources)
                    .and_then(|meta| meta.total_bytes)
            };
            let metadata_name = if dialog.input_mode == AddDownloadInputModeView::MetadataFiles {
                dialog.metadata_files.first().and_then(|file| {
                    file.path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
            } else {
                dialog
                    .probed_metadata_for_sources(&sources)
                    .and_then(|meta| meta.resolved_filename.clone())
            };
            let mut advanced = if dialog.input_mode == AddDownloadInputModeView::Links {
                dialog.collect_advanced_options(cx)
            } else {
                AddDownloadAdvancedOptionsView::default()
            };
            if dialog.input_mode == AddDownloadInputModeView::Links
                && let Some(matched) = dialog.matched_preset_for_sources(&sources)
            {
                if advanced.referer.trim().is_empty()
                    && let Some(referer) = matched.referer
                {
                    advanced.referer = referer;
                }
                if advanced.user_agent.trim().is_empty()
                    && let Some(ua) = matched.user_agent
                {
                    advanced.user_agent = ua;
                }
                if advanced.headers.trim().is_empty() && !matched.headers.is_empty() {
                    advanced.headers = matched.headers.join("\n");
                }
            }
            let (sources, mode) = if dialog.input_mode == AddDownloadInputModeView::Links
                && dialog.use_mirror_rewrite
            {
                let rules = to_domain_mirror_rules(&dialog.mirror_rules);
                if !rules.is_empty() && !sources.is_empty() {
                    if sources.len() == 1
                        && dialog.mirror_rules.keep_original_as_mirror
                        && let AddDownloadSourceView::Uri { line, uri } = &sources[0]
                    {
                        let res = ariadeck_domain::rewrite_uri_with_rules(uri, &rules);
                        if res.was_rewritten() {
                            (
                                vec![
                                    AddDownloadSourceView::Uri {
                                        line: *line,
                                        uri: res.rewritten,
                                    },
                                    AddDownloadSourceView::Uri {
                                        line: *line,
                                        uri: res.original,
                                    },
                                ],
                                AddDownloadModeView::Mirrors,
                            )
                        } else {
                            (sources, dialog.mode)
                        }
                    } else {
                        let mut originals = Vec::new();
                        let mut rewritten_sources = sources
                            .into_iter()
                            .map(|source| match source {
                                AddDownloadSourceView::Uri { line, uri } => {
                                    let res = ariadeck_domain::rewrite_uri_with_rules(&uri, &rules);
                                    if dialog.mode == AddDownloadModeView::Mirrors
                                        && dialog.mirror_rules.keep_original_as_mirror
                                        && res.was_rewritten()
                                    {
                                        originals.push(AddDownloadSourceView::Uri {
                                            line,
                                            uri: res.original,
                                        });
                                    }
                                    AddDownloadSourceView::Uri {
                                        line,
                                        uri: res.rewritten,
                                    }
                                }
                                other => other,
                            })
                            .collect::<Vec<_>>();
                        for original in originals {
                            let AddDownloadSourceView::Uri {
                                uri: ref orig_uri, ..
                            } = original
                            else {
                                continue;
                            };
                            let already_present = rewritten_sources.iter().any(|existing| {
                                matches!(existing, AddDownloadSourceView::Uri { uri, .. } if uri == orig_uri)
                            });
                            if !already_present {
                                rewritten_sources.push(original);
                            }
                        }
                        (rewritten_sources, dialog.mode)
                    }
                } else {
                    (sources, dialog.mode)
                }
            } else {
                (sources, dialog.mode)
            };
            (
                dialog.input_mode,
                mode,
                dialog.file_conflict,
                dialog.category_id.clone(),
                dialog.from_bridge,
                sources,
                metadata_name,
                required_bytes,
                advanced,
            )
        };

        let Some(session) = self
            .snapshot
            .commands_available()
            .then(|| self.snapshot.engine_session())
            .flatten()
        else {
            view.update(cx, |dialog, cx| {
                dialog.error = Some(stale_session_error());
                cx.notify();
            });
            cx.notify();
            return;
        };

        let request_id = self.allocate_request_id();
        view.update(cx, |dialog, cx| {
            dialog.pending = Some(PendingAddDownload {
                request_id,
                session: session.clone(),
            });
            dialog.error = None;
            cx.notify();
        });
        self.set_add_dialog_busy(cx);
        if from_bridge {
            // One confirmed hand-off unlocks auto-submit for the rest of the
            // session (D-045 §6). A dialog the user cancels does not.
            self.bridge_auto_submit_unlocked = true;
        }
        // Parse and resolve category routing once per submission.
        let hint = filename_hint_for_add(&sources, metadata_name.as_deref());
        let category_id = resolve_add_category_id(
            &self.settings.categories,
            manual_category_id.as_deref(),
            hint.as_deref(),
        );
        let destination = category_directory(
            &self.settings.categories,
            category_id.as_deref(),
            &self.settings.download_directory,
        );
        cx.emit(AppShellEvent::AddDownloadRequested(
            AddDownloadRequestView {
                request_id,
                session,
                sources,
                mode: if input_mode == AddDownloadInputModeView::Links {
                    mode
                } else {
                    AddDownloadModeView::SeparateTasks
                },
                destination,
                category_id,
                required_bytes,
                file_conflict: if input_mode == AddDownloadInputModeView::Links {
                    file_conflict
                } else {
                    FileConflictPolicyView::Reject
                },
                advanced,
            },
        ));
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_add_input_mode(
        &mut self,
        mode: AddDownloadInputModeView,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.add_dialog_view().cloned() {
            view.update(cx, |dialog, cx| dialog.set_input_mode(mode, cx));
            cx.notify();
        }
    }

    #[must_use]
    pub fn can_open_metadata_paths(&self) -> bool {
        if !self.snapshot.commands_available()
            || self.pending_task_command.is_some()
            || self.pending_batch_command.is_some()
        {
            return false;
        }
        match &self.active_modal {
            None => true,
            Some(ActiveModal::AddDownload { busy, .. }) => !*busy,
            Some(_) => false,
        }
    }

    #[must_use]
    pub fn can_open_magnet_uris(&self) -> bool {
        self.snapshot.commands_available()
            && self.active_modal.is_none()
            && self.pending_task_command.is_none()
            && self.pending_batch_command.is_none()
    }

    /// Open the add-download dialog with external magnet links awaiting confirmation.
    #[must_use]
    pub fn open_magnet_uris(
        &mut self,
        uris: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_open_magnet_uris()
            || uris.is_empty()
            || uris
                .iter()
                .any(|uri| ariadeck_domain::magnet_info_hash(uri).is_none())
        {
            return false;
        }
        self.open_prefilled_links_dialog(uris, false, window, cx)
    }

    /// Whether the shell can accept clipboard-captured download links right now.
    ///
    /// Uses the same modal/command guard as magnet launches and also defers
    /// while Settings is open so clipboard copies never discard unsaved drafts.
    #[must_use]
    pub fn can_open_clipboard_uris(&self) -> bool {
        self.page != AppPage::Settings && self.can_open_magnet_uris()
    }

    /// Open the add-download dialog with clipboard-captured links awaiting confirmation.
    #[must_use]
    pub fn open_clipboard_uris(
        &mut self,
        uris: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_open_clipboard_uris() || uris.is_empty() {
            return false;
        }
        self.open_prefilled_links_dialog(uris, true, window, cx)
    }

    fn open_prefilled_links_dialog(
        &mut self,
        mut uris: Vec<String>,
        apply_presets_and_probe: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut known = HashSet::new();
        uris.retain(|uri| known.insert(uri.clone()));
        if uris.is_empty() {
            return false;
        }
        self.open_add_download(&OpenAddDownload, window, cx);
        let Some(view) = self.add_dialog_view().cloned() else {
            return false;
        };
        let joined = uris.join("\n");
        view.update(cx, |dialog, cx| {
            dialog
                .add_input
                .update(cx, |input, cx| input.set_value(joined, window, cx));
            if apply_presets_and_probe {
                dialog.on_links_text_changed(window, cx);
            }
            cx.notify();
        });
        cx.notify();
        true
    }

    /// Whether the shell can accept browser-bridge downloads right now.
    ///
    /// Same gate as magnet links, so a forwarded download never clobbers input
    /// the user is already editing.
    #[must_use]
    pub fn can_open_bridge_downloads(&self) -> bool {
        self.can_open_magnet_uris()
    }

    /// Whether a forwarded download will stop for confirmation (D-045 §6).
    ///
    /// Auto-submit is opt-in. With cookies also enabled, the first hand-off of
    /// the session is confirmed anyway: that combination is the highest-impact
    /// configuration and does not get a fully silent path.
    #[must_use]
    pub fn bridge_requires_confirmation(&self) -> bool {
        !self.settings.browser_bridge.auto_submit
            || (self.settings.browser_bridge.allow_cookies && !self.bridge_auto_submit_unlocked)
    }

    /// Take browser-bridge downloads and either fill the dialog for confirmation
    /// or submit them, per [`Self::bridge_requires_confirmation`].
    #[must_use]
    pub fn accept_bridge_downloads(
        &mut self,
        downloads: &[BridgeDownloadView],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let consumed = self.open_bridge_downloads(downloads, window, cx);
        if consumed > 0 && !self.bridge_requires_confirmation() {
            self.submit_add_download(cx);
        }
        consumed
    }

    /// Fill the add-download dialog from browser-bridge downloads **without
    /// submitting** (D-045 confirm policy).
    #[must_use]
    pub fn open_bridge_downloads(
        &mut self,
        downloads: &[BridgeDownloadView],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let Some(first) = downloads.first() else {
            return 0;
        };
        if !self.can_open_bridge_downloads() {
            return 0;
        }
        let group_len = downloads
            .iter()
            .take_while(|download| download.shares_headers_with(first))
            .count();

        let mut known = HashSet::new();
        let urls = downloads[..group_len]
            .iter()
            .map(|download| download.url.clone())
            .filter(|url| known.insert(url.clone()))
            .collect::<Vec<_>>();
        if urls.is_empty() {
            return 0;
        }

        self.open_add_download(&OpenAddDownload, window, cx);
        let Some(view) = self.add_dialog_view().cloned() else {
            return 0;
        };
        let joined = urls.join("\n");
        let has_headers =
            !first.referer.is_empty() || !first.user_agent.is_empty() || first.cookie.is_some();
        let referer = first.referer.clone();
        let user_agent = first.user_agent.clone();
        let cookie = first
            .cookie
            .clone()
            .map(SecretStringView::into_inner)
            .unwrap_or_default();
        view.update(cx, |dialog, cx| {
            dialog.from_bridge = true;
            dialog
                .add_input
                .update(cx, |input, cx| input.set_value(joined, window, cx));
            if has_headers {
                dialog
                    .add_inputs
                    .referer
                    .update(cx, |input, cx| input.set_value(referer, window, cx));
                dialog
                    .add_inputs
                    .user_agent
                    .update(cx, |input, cx| input.set_value(user_agent, window, cx));
                dialog
                    .add_inputs
                    .cookie
                    .update(cx, |input, cx| input.set_value(cookie, window, cx));
                // Reveal what was prefilled. Carrying a cookie silently would hide
                // the most sensitive part of the request from whoever confirms it.
                dialog.advanced_open = true;
            }
            dialog.apply_matched_preset_to_inputs(window, cx);
            cx.notify();
        });
        cx.notify();
        group_len
    }

    fn request_add_url_probe(
        &mut self,
        url: String,
        referer: String,
        user_agent: String,
        headers: String,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.add_dialog_view().cloned() else {
            return;
        };
        let request_id = self.allocate_request_id();
        view.update(cx, |dialog, cx| {
            dialog.probe_pending = Some(PendingUrlProbe {
                request_id,
                url: url.clone(),
            });
            dialog.probe_error = None;
            cx.notify();
        });
        cx.emit(AppShellEvent::ProbeDownloadUrlRequested(
            ProbeDownloadUrlRequestView {
                request_id,
                url,
                referer,
                user_agent,
                headers,
            },
        ));
    }

    pub fn set_add_probe_result(
        &mut self,
        result: ProbeDownloadUrlResultView,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.add_dialog_view().cloned() else {
            return;
        };
        view.update(cx, |dialog, cx| {
            if dialog
                .probe_pending
                .as_ref()
                .is_none_or(|pending| pending.request_id != result.request_id)
            {
                return;
            }
            dialog.probe_pending = None;
            match result.outcome {
                Ok(meta) => {
                    dialog.probe_error = None;
                    dialog.probe_result = Some((result.url, meta));
                }
                Err(error) => {
                    dialog.probe_result = None;
                    dialog.probe_error = Some(error);
                }
            }
            cx.notify();
        });
        cx.notify();
    }

    /// Open the add-download dialog and enqueue metadata files for preview.
    #[must_use]
    pub fn open_metadata_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_open_metadata_paths() {
            return false;
        }
        if self.add_dialog_view().is_none() {
            self.open_add_download(&OpenAddDownload, window, cx);
        }
        let Some(view) = self.add_dialog_view().cloned() else {
            return false;
        };
        if view.read(cx).is_busy() {
            return false;
        }

        let mut known = view
            .read(cx)
            .metadata_files
            .iter()
            .map(|preview| metadata_path_key(&preview.path))
            .collect::<HashSet<_>>();
        let mut invalid = Vec::new();
        let mut accepted = Vec::new();
        for path in paths {
            if metadata_kind_from_path(&path).is_none() {
                invalid.push(path);
                continue;
            }
            if known.insert(metadata_path_key(&path)) {
                accepted.push(path);
            }
        }
        let error = if invalid.is_empty() {
            None
        } else {
            Some(OperationErrorView {
                code: "validation.unsupported_metadata_file".into(),
                summary: format!(
                    "Skipped {} file{}; supported extensions are .torrent, .metalink, and .meta4.",
                    invalid.len(),
                    if invalid.len() == 1 { "" } else { "s" }
                ),
                retryable: false,
            })
        };
        let preview_request = if accepted.is_empty() {
            None
        } else {
            let request_id = self.allocate_request_id();
            Some((request_id, accepted))
        };
        view.update(cx, |dialog, cx| {
            dialog.input_mode = AddDownloadInputModeView::MetadataFiles;
            dialog.mode = AddDownloadModeView::SeparateTasks;
            dialog.file_conflict = FileConflictPolicyView::Reject;
            dialog.results.clear();
            dialog.error = error;
            if let Some((request_id, ref paths)) = preview_request {
                dialog.preview_pending = Some(PendingMetadataPreview {
                    request_id,
                    paths: paths.clone(),
                });
            }
            cx.notify();
        });
        if let Some((request_id, paths)) = preview_request {
            self.set_add_dialog_busy(cx);
            cx.emit(AppShellEvent::AddDownloadMetadataPreviewRequested(
                AddDownloadMetadataPreviewRequestView { request_id, paths },
            ));
        }
        cx.notify();
        true
    }

    #[cfg(test)]
    pub(crate) fn remove_metadata_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(view) = self.add_dialog_view().cloned() {
            view.update(cx, |dialog, cx| dialog.remove_metadata_file(index, cx));
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn toggle_metadata_file_entry(
        &mut self,
        preview_index: usize,
        file_index: u32,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.add_dialog_view().cloned() {
            view.update(cx, |dialog, cx| {
                dialog.toggle_metadata_file_entry(preview_index, file_index, cx)
            });
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn toggle_all_metadata_file_entries(
        &mut self,
        preview_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.add_dialog_view().cloned() {
            view.update(cx, |dialog, cx| {
                dialog.toggle_all_metadata_file_entries(preview_index, cx)
            });
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn toggle_add_advanced(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.add_dialog_view().cloned() {
            view.update(cx, |dialog, cx| dialog.toggle_advanced(cx));
            cx.notify();
        }
    }
}
