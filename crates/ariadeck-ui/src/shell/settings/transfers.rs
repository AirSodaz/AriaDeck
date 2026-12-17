//! Settings `transfers` section logic and rendering for `SettingsPanelView` and `AppShell`.

use super::*;

impl AppShell {
    pub(super) fn request_tracker_list_refresh_with_draft(
        &mut self,
        draft: TrackerListSettingsView,
        network_override: Option<Box<TrackerRefreshNetworkOverrideView>>,
        cx: &mut Context<Self>,
    ) {
        if self.pending_settings_save.is_some() || self.pending_tracker_refresh.is_some() {
            return;
        }
        // Mirror the form draft into settings so desktop can read URL/source for this fetch.
        self.settings.tracker_list = draft;
        let request_id = self.allocate_request_id();
        self.pending_tracker_refresh = Some(request_id);
        if let Some(panel) = self.settings_panel_entity() {
            panel.update(cx, |panel, cx| {
                panel.pending_tracker_refresh = true;
                panel.settings_page.error = None;
                cx.notify();
            });
        }
        cx.emit(AppShellEvent::TrackerListRefreshRequested {
            request_id,
            network_override,
        });
        cx.notify();
    }

    pub fn set_tracker_list_refresh_result(
        &mut self,
        result: crate::TrackerListRefreshResultView,
        cx: &mut Context<Self>,
    ) {
        let crate::TrackerListRefreshResultView {
            request_id,
            settings,
            tracker_count,
            failed_sources,
            outcome,
            auto,
        } = result;
        if self.pending_tracker_refresh != Some(request_id) && !auto {
            return;
        }
        if self.pending_tracker_refresh == Some(request_id) {
            self.pending_tracker_refresh = None;
            if let Some(panel) = self.settings_panel_entity() {
                panel.update(cx, |panel, cx| {
                    panel.pending_tracker_refresh = false;
                    cx.notify();
                });
            }
        }
        match outcome {
            Ok(()) => {
                if let Some(settings) = settings {
                    self.apply_settings(settings, None, cx);
                }
                if !auto {
                    let message = if failed_sources > 0 {
                        self.t_args(
                            "notice-settings-tracker-refreshed-partial",
                            &[
                                ("count", FluentValue::from(tracker_count as i64)),
                                ("failed", FluentValue::from(failed_sources as i64)),
                            ],
                        )
                    } else {
                        self.t_args(
                            "notice-settings-tracker-refreshed",
                            &[("count", FluentValue::from(tracker_count as i64))],
                        )
                    };
                    self.show_notice(message, false, cx);
                }
            }
            Err(error) => {
                if !auto {
                    if let Some(panel) = self.settings_panel_entity() {
                        panel.update(cx, |panel, cx| {
                            panel.settings_page.error = Some(error);
                            cx.notify();
                        });
                    }
                    cx.notify();
                }
            }
        }
    }
}

impl SettingsPanelView {
    /// Save dirty speed-limit, transfer-policy, and/or tracker-list fields.
    /// Used by the Transfers category footer so groups persist together.
    pub(crate) fn submit_transfers(&mut self, cx: &mut Context<Self>) {
        if self.is_pending() {
            return;
        }
        let speed_limit_draft = self.read_speed_limit_draft(cx);
        let transfer_policy_draft = self.read_transfer_policy_draft(cx);
        let tracker_list_draft = self.read_tracker_list_draft(cx);
        let sl_dirty = speed_limit_draft != self.settings.speed_limits;
        let tp_dirty = transfer_policy_draft != self.settings.transfer_policy;
        let tl_dirty = tracker_list_draft != self.settings.tracker_list;
        if !sl_dirty && !tp_dirty && !tl_dirty {
            return;
        }
        if sl_dirty && !speed_limit_draft.is_valid() {
            self.settings_page.error = Some(OperationErrorView {
                code: "settings.invalid_speed_limit".into(),
                summary: self.t("error-settings-invalid-speed-limit"),
                retryable: false,
            });
            cx.notify();
            return;
        }
        if tp_dirty && !transfer_policy_draft.is_valid() {
            self.settings_page.error = Some(OperationErrorView {
                code: "settings.invalid_transfer_policy".into(),
                summary: self.t("error-settings-invalid-transfer-policy"),
                retryable: false,
            });
            cx.notify();
            return;
        }
        if tl_dirty && let Err((code, key)) = tracker_list_draft.validate() {
            self.settings_page.error = Some(OperationErrorView {
                code: code.into(),
                summary: self.t(key),
                retryable: false,
            });
            cx.notify();
            return;
        }
        let mut settings = self.settings.clone();
        if sl_dirty {
            settings.speed_limits = speed_limit_draft;
        }
        if tp_dirty {
            settings.transfer_policy = transfer_policy_draft;
        }
        if tl_dirty {
            settings.tracker_list = tracker_list_draft;
        }
        let source = if tl_dirty || (sl_dirty && tp_dirty) {
            SettingsSaveSource::Transfers
        } else if sl_dirty {
            SettingsSaveSource::SpeedLimit
        } else if tp_dirty {
            SettingsSaveSource::TransferPolicy
        } else {
            return;
        };
        self.request_settings_save(settings, ProxyPasswordUpdateView::Unchanged, source, cx);
    }

    pub(super) fn read_speed_limit_draft(&self, cx: &Context<Self>) -> SpeedLimitSettingsView {
        SpeedLimitSettingsView {
            download_limit: self
                .settings_inputs
                .download_limit
                .read(cx)
                .value()
                .trim()
                .into(),
            upload_limit: self
                .settings_inputs
                .upload_limit
                .read(cx)
                .value()
                .trim()
                .into(),
        }
    }

    pub(super) fn read_transfer_policy_draft(
        &self,
        cx: &Context<Self>,
    ) -> TransferPolicySettingsView {
        TransferPolicySettingsView {
            max_concurrent_downloads: self
                .settings_inputs
                .max_concurrent
                .read(cx)
                .value()
                .trim()
                .into(),
            max_connection_per_server: self
                .settings_inputs
                .max_connection
                .read(cx)
                .value()
                .trim()
                .into(),
            split: self.settings_inputs.split.read(cx).value().trim().into(),
            min_split_size: self
                .settings_inputs
                .min_split_size
                .read(cx)
                .value()
                .trim()
                .into(),
            file_allocation: self.settings_page.draft_file_allocation,
            check_integrity: self.settings_page.draft_check_integrity,
        }
    }

    pub(super) fn read_tracker_list_draft(&self, cx: &Context<Self>) -> TrackerListSettingsView {
        TrackerListSettingsView {
            enabled: self.settings_page.draft_tracker_enabled,
            source: self.settings_page.draft_tracker_source,
            curated_presets: self.settings_page.draft_tracker_presets.clone(),
            custom_urls: self
                .settings_inputs
                .tracker_custom_urls
                .read(cx)
                .value()
                .trim()
                .into(),
            auto_refresh: self.settings_page.draft_tracker_auto_refresh,
            // Timestamp is owned by successful network refresh, not the form.
            last_refreshed_at: self.settings.tracker_list.last_refreshed_at,
            list_text: self
                .settings_inputs
                .tracker_list_text
                .read(cx)
                .value()
                .into(),
        }
    }

    pub(super) fn sync_tracker_list_fields_from_settings(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let tracker = self.settings.tracker_list.clone();
        self.settings_page.draft_tracker_enabled = tracker.enabled;
        self.settings_page.draft_tracker_source = tracker.source;
        self.settings_page.draft_tracker_presets = tracker.curated_presets;
        self.settings_page.draft_tracker_auto_refresh = tracker.auto_refresh;
        if let Some(window) = window {
            self.settings_inputs
                .tracker_custom_urls
                .update(cx, |input, cx| {
                    input.set_value(tracker.custom_urls.clone(), window, cx);
                });
            self.settings_inputs
                .tracker_list_text
                .update(cx, |input, cx| {
                    input.set_value(tracker.list_text.clone(), window, cx);
                });
        }
    }

    pub(crate) fn toggle_tracker_list_enabled(&mut self, cx: &mut Context<Self>) {
        if self.is_pending() {
            return;
        }
        self.settings_page.draft_tracker_enabled = !self.settings_page.draft_tracker_enabled;
        self.settings_page.error = None;
        cx.notify();
    }

    pub(crate) fn select_tracker_list_source(
        &mut self,
        source: TrackerListSourceView,
        cx: &mut Context<Self>,
    ) {
        if self.is_pending() {
            return;
        }
        if self.settings_page.draft_tracker_source == source {
            return;
        }
        self.settings_page.draft_tracker_source = source;
        self.settings_page.error = None;
        cx.notify();
    }

    pub(crate) fn toggle_tracker_preset(
        &mut self,
        preset: TrackerListPresetView,
        cx: &mut Context<Self>,
    ) {
        if self.is_pending() {
            return;
        }
        if let Some(pos) = self
            .settings_page
            .draft_tracker_presets
            .iter()
            .position(|item| *item == preset)
        {
            if self.settings_page.draft_tracker_presets.len() <= 1 {
                return;
            }
            self.settings_page.draft_tracker_presets.remove(pos);
        } else {
            self.settings_page.draft_tracker_presets.push(preset);
        }
        self.settings_page.error = None;
        cx.notify();
    }

    pub(crate) fn toggle_tracker_list_auto_refresh(&mut self, cx: &mut Context<Self>) {
        if self.is_pending() {
            return;
        }
        self.settings_page.draft_tracker_auto_refresh =
            !self.settings_page.draft_tracker_auto_refresh;
        self.settings_page.error = None;
        cx.notify();
    }

    pub(crate) fn format_and_dedupe_tracker_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_pending() || self.pending_tracker_refresh {
            return;
        }
        let raw = self
            .settings_inputs
            .tracker_list_text
            .read(cx)
            .value()
            .to_string();
        let parsed = ariadeck_domain::parse_tracker_list_detailed(&raw);
        let formatted = ariadeck_domain::format_tracker_list_text(&parsed.trackers);
        self.settings_inputs
            .tracker_list_text
            .update(cx, |input, cx| {
                input.set_value(formatted, window, cx);
            });
        self.settings_page.error = None;
        cx.notify();
    }

    pub(crate) fn clear_tracker_list_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_pending() || self.pending_tracker_refresh {
            return;
        }
        self.settings_inputs
            .tracker_list_text
            .update(cx, |input, cx| {
                input.set_value("", window, cx);
            });
        self.settings_page.error = None;
        cx.notify();
    }

    pub(crate) fn request_tracker_list_refresh(&mut self, cx: &mut Context<Self>) {
        if self.is_pending() || self.pending_tracker_refresh {
            return;
        }
        let draft = self.read_tracker_list_draft(cx);
        if let Err((code, key)) = draft.validate() {
            self.settings_page.error = Some(OperationErrorView {
                code: code.into(),
                summary: self.t(key),
                retryable: false,
            });
            cx.notify();
            return;
        }
        let (proxy_draft, password_update) = self.read_proxy_draft(cx);
        let mirror_rules_draft = self.preview_draft_mirror_rules(cx);
        let network_dirty = proxy_draft != self.settings.download_proxy
            || !matches!(password_update, ProxyPasswordUpdateView::Unchanged)
            || mirror_rules_draft != self.settings.mirror_rules;
        let network_override = network_dirty.then(|| {
            Box::new(TrackerRefreshNetworkOverrideView {
                download_proxy: proxy_draft,
                proxy_password: password_update,
                mirror_rules: mirror_rules_draft,
            })
        });
        self.settings.tracker_list = draft.clone();
        self.pending_tracker_refresh = true;
        self.settings_page.error = None;
        cx.emit(SettingsPanelEvent::RefreshTrackerList {
            draft: Box::new(draft),
            network_override,
        });
        cx.notify();
    }

    fn format_tracker_last_refreshed(&self, ts: i64) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(ts);
        let seconds_ago = u64::try_from(now.saturating_sub(ts).max(0)).unwrap_or(0);
        if seconds_ago < 60 {
            self.t("settings-tracker-time-just-now")
        } else if seconds_ago < 3_600 {
            self.t_args(
                "settings-tracker-time-minutes",
                &[("count", FluentValue::from((seconds_ago / 60) as i64))],
            )
        } else if seconds_ago < 86_400 {
            self.t_args(
                "settings-tracker-time-hours",
                &[("count", FluentValue::from((seconds_ago / 3_600) as i64))],
            )
        } else {
            self.t_args(
                "settings-tracker-time-days",
                &[("count", FluentValue::from((seconds_ago / 86_400) as i64))],
            )
        }
    }

    pub(super) fn sync_speed_limit_fields_from_settings(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let speed_limits = self.settings.speed_limits.clone();
        if let Some(window) = window {
            self.settings_inputs.download_limit.update(cx, |input, cx| {
                input.set_value(speed_limits.download_limit.clone(), window, cx);
            });
            self.settings_inputs.upload_limit.update(cx, |input, cx| {
                input.set_value(speed_limits.upload_limit.clone(), window, cx);
            });
        }
    }

    pub(super) fn sync_transfer_policy_fields_from_settings(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let policy = self.settings.transfer_policy.clone();
        if let Some(window) = window {
            self.settings_inputs.max_concurrent.update(cx, |input, cx| {
                input.set_value(policy.max_concurrent_downloads.clone(), window, cx);
            });
            self.settings_inputs.max_connection.update(cx, |input, cx| {
                input.set_value(policy.max_connection_per_server.clone(), window, cx);
            });
            self.settings_inputs.split.update(cx, |input, cx| {
                input.set_value(policy.split.clone(), window, cx);
            });
            self.settings_inputs.min_split_size.update(cx, |input, cx| {
                input.set_value(policy.min_split_size.clone(), window, cx);
            });
        }
    }

    pub(crate) fn select_file_allocation(
        &mut self,
        method: FileAllocationView,
        cx: &mut Context<Self>,
    ) {
        if self.is_pending() {
            return;
        }
        if self.settings_page.draft_file_allocation == method {
            return;
        }
        self.settings_page.draft_file_allocation = method;
        self.settings_page.error = None;
        cx.notify();
    }

    pub(crate) fn toggle_check_integrity(&mut self, cx: &mut Context<Self>) {
        if self.is_pending() {
            return;
        }
        self.settings_page.draft_check_integrity = !self.settings_page.draft_check_integrity;
        self.settings_page.error = None;
        cx.notify();
    }

    pub(super) fn render_settings_transfers_sections(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(SettingsSectionId, Div)> {
        let colors = self.theme.colors;
        let pending = self.is_pending();
        let allocation_selected = FileAllocationView::all()
            .iter()
            .position(|method| *method == self.settings_page.draft_file_allocation)
            .unwrap_or(1);
        let allocation_panel = cx.entity().downgrade();
        let allocation_control = SegmentedControl::new(
            "settings-file-allocation",
            FileAllocationView::all().map(|method| {
                Segment::new(self.t(match method {
                    FileAllocationView::None => "settings-file-allocation-none",
                    FileAllocationView::Prealloc => "settings-file-allocation-prealloc",
                    FileAllocationView::Trunc => "settings-file-allocation-trunc",
                    FileAllocationView::Falloc => "settings-file-allocation-falloc",
                }))
            }),
            allocation_selected,
            self.theme,
        )
        .aria_label(self.t("settings-file-allocation-aria"))
        .disabled(pending)
        .on_select(move |index, _window, cx| {
            let method = FileAllocationView::all()
                .get(index)
                .copied()
                .unwrap_or_default();
            allocation_panel
                .update(cx, |panel, cx| panel.select_file_allocation(method, cx))
                .ok();
        });
        let draft_check_integrity = self.settings_page.draft_check_integrity;
        let integrity_panel = cx.entity().downgrade();
        let speed_section = settings_section_owned(self.t("settings-speed-limits"), colors).child(
            div()
                .py_4()
                .max_w(px(760.0))
                .flex()
                .gap_3()
                .child(
                    settings_labeled_input(
                        self.t("settings-download-limit"),
                        &self.settings_inputs.download_limit,
                        colors,
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .child(
                    settings_labeled_input(
                        self.t("settings-upload-limit"),
                        &self.settings_inputs.upload_limit,
                        colors,
                    )
                    .flex_1()
                    .min_w_0(),
                ),
        );
        let policy_section = settings_section_owned(self.t("settings-transfer-policy"), colors)
            .child(
                div()
                    .pt_4()
                    .pb_2()
                    .max_w(px(760.0))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                settings_labeled_input(
                                    self.t("settings-max-concurrent"),
                                    &self.settings_inputs.max_concurrent,
                                    colors,
                                )
                                .flex_1()
                                .min_w_0(),
                            )
                            .child(
                                settings_labeled_input(
                                    self.t("settings-connections-per-server"),
                                    &self.settings_inputs.max_connection,
                                    colors,
                                )
                                .flex_1()
                                .min_w_0(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                settings_labeled_input(
                                    self.t("settings-split"),
                                    &self.settings_inputs.split,
                                    colors,
                                )
                                .flex_1()
                                .min_w_0(),
                            )
                            .child(
                                settings_labeled_input(
                                    self.t("settings-min-split-size"),
                                    &self.settings_inputs.min_split_size,
                                    colors,
                                )
                                .flex_1()
                                .min_w_0(),
                            ),
                    ),
            )
            .child(settings_section_row_owned(
                self.t("settings-file-allocation"),
                Some(self.t("settings-file-allocation-desc")),
                allocation_control,
                colors,
            ))
            .child(settings_section_row_owned(
                self.t("settings-integrity-check"),
                Some(self.t("settings-integrity-check-desc")),
                Switch::new("toggle-check-integrity")
                    .checked(draft_check_integrity)
                    .accessibility_label(if draft_check_integrity {
                        self.t("settings-integrity-check-disable")
                    } else {
                        self.t("settings-integrity-check-enable")
                    })
                    .disabled(pending)
                    .on_change(move |_, _, cx| {
                        integrity_panel
                            .update(cx, |panel, cx| {
                                panel.toggle_check_integrity(cx);
                            })
                            .ok();
                    }),
                colors,
            ))
            .child(
                div()
                    .pt_3()
                    .max_w(px(760.0))
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child(self.t("settings-transfer-policy-hint")),
            );
        vec![
            (SettingsSectionId::SpeedLimits, speed_section),
            (SettingsSectionId::TransferPolicy, policy_section),
            (
                SettingsSectionId::TrackerList,
                self.render_settings_tracker_list(cx),
            ),
        ]
    }

    fn render_settings_tracker_list(&mut self, cx: &mut Context<Self>) -> Div {
        let colors = self.theme.colors;
        let mono_font_family = cx.theme().mono_font_family.clone();
        let pending = self.is_pending() || self.pending_tracker_refresh;
        let enabled = self.settings_page.draft_tracker_enabled;
        let auto_refresh = self.settings_page.draft_tracker_auto_refresh;
        let source = self.settings_page.draft_tracker_source;
        let selected_presets = self.settings_page.draft_tracker_presets.clone();
        let raw_list_text = self
            .settings_inputs
            .tracker_list_text
            .read(cx)
            .value()
            .to_string();
        let parsed = ariadeck_domain::parse_tracker_list_detailed(&raw_list_text);
        let tracker_count = parsed.trackers.len();
        let has_list_text = !raw_list_text.trim().is_empty();
        let has_diagnostics =
            parsed.invalid_count > 0 || parsed.duplicate_count > 0 || parsed.truncated_count > 0;
        let last_refreshed = self.settings.tracker_list.last_refreshed_at;
        let source_selected = source.index();
        let source_panel = cx.entity().downgrade();
        let source_control = SegmentedControl::new(
            "settings-tracker-source",
            TrackerListSourceView::all().map(|item| Segment::new(self.t(item.message_key()))),
            source_selected,
            self.theme,
        )
        .aria_label(self.t("settings-tracker-source-aria"))
        .disabled(pending)
        .on_select(move |index, _window, cx| {
            let source = match index {
                1 => TrackerListSourceView::Custom,
                2 => TrackerListSourceView::Both,
                _ => TrackerListSourceView::Curated,
            };
            source_panel
                .update(cx, |panel, cx| panel.select_tracker_list_source(source, cx))
                .ok();
        });
        let enable_panel = cx.entity().downgrade();
        let auto_panel = cx.entity().downgrade();
        let resize_panel = cx.entity().downgrade();
        let input_height = self.tracker_list_input_height;
        settings_section_owned(self.t("settings-tracker-list"), colors)
            .child(
                div()
                    .mt_3()
                    .mb_1()
                    .max_w(px(760.0))
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child(self.t("settings-tracker-list-desc")),
            )
            .child(settings_section_row_owned(
                self.t("settings-tracker-enabled"),
                Some(self.t("settings-tracker-enabled-desc")),
                Switch::new("toggle-tracker-enabled")
                    .checked(enabled)
                    .accessibility_label(self.t("settings-tracker-enabled-aria"))
                    .disabled(pending)
                    .on_change(move |_, _, cx| {
                        enable_panel
                            .update(cx, |panel, cx| panel.toggle_tracker_list_enabled(cx))
                            .ok();
                    }),
                colors,
            ))
            .child(settings_section_row_owned(
                self.t("settings-tracker-source"),
                Some(self.t("settings-tracker-source-desc")),
                source_control,
                colors,
            ))
            .when(source.uses_curated(), |section| {
                let mut preset_row = div().flex().flex_wrap().gap_2();
                for preset in TrackerListPresetView::all() {
                    let is_selected = selected_presets.contains(&preset);
                    let mut button =
                        KitButton::new(SharedString::from(format!("tracker-preset-{preset:?}")))
                            .small()
                            .compact()
                            .label(self.t(preset.message_key()))
                            .disabled(pending)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_tracker_preset(preset, cx);
                            }));
                    if is_selected {
                        button = button.primary();
                    }
                    preset_row = preset_row.child(button);
                }
                section.child(
                    div()
                        .py_3()
                        .max_w(px(760.0))
                        .border_b_1()
                        .border_color(colors.border)
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors.text_primary)
                                        .child(self.t("settings-tracker-presets")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(colors.text_muted)
                                        .child(self.t("settings-tracker-presets-desc")),
                                ),
                        )
                        .child(preset_row),
                )
            })
            .when(source.uses_custom(), |section| {
                section.child(
                    div()
                        .pt_3()
                        .pb_3()
                        .max_w(px(760.0))
                        .border_b_1()
                        .border_color(colors.border)
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.text_secondary)
                                .child(self.t("settings-tracker-custom-urls")),
                        )
                        .child(
                            Textarea::new(&self.settings_inputs.tracker_custom_urls)
                                .h(px(88.0))
                                .font_family(mono_font_family.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(colors.text_muted)
                                .child(self.t("settings-tracker-custom-urls-hint")),
                        ),
                )
            })
            .child(settings_section_row_owned(
                self.t("settings-tracker-auto-refresh"),
                Some(self.t("settings-tracker-auto-refresh-desc")),
                Switch::new("toggle-tracker-auto-refresh")
                    .checked(auto_refresh)
                    .accessibility_label(self.t("settings-tracker-auto-refresh-aria"))
                    .disabled(pending)
                    .on_change(move |_, _, cx| {
                        auto_panel
                            .update(cx, |panel, cx| panel.toggle_tracker_list_auto_refresh(cx))
                            .ok();
                    }),
                colors,
            ))
            .child(
                div()
                    .pt_3()
                    .max_w(px(760.0))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                KitButton::new("refresh-tracker-list")
                                    .label(self.t("settings-tracker-refresh"))
                                    .accessibility_label(self.t("settings-tracker-refresh-aria"))
                                    .disabled(pending)
                                    .loading(self.pending_tracker_refresh)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.request_tracker_list_refresh(cx);
                                    })),
                            )
                            .child(div().text_xs().text_color(colors.text_muted).child(
                                match last_refreshed {
                                    Some(ts) => {
                                        let when = self.format_tracker_last_refreshed(ts);
                                        self.t_args(
                                            "settings-tracker-last-refreshed",
                                            &[
                                                ("count", FluentValue::from(tracker_count as i64)),
                                                ("when", FluentValue::from(when)),
                                            ],
                                        )
                                    }
                                    None => self.t_args(
                                        "settings-tracker-never-refreshed",
                                        &[("count", FluentValue::from(tracker_count as i64))],
                                    ),
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(colors.text_secondary)
                                            .child(self.t("settings-tracker-list-text")),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                KitButton::new("format-dedupe-tracker-list")
                                                    .ghost()
                                                    .small()
                                                    .compact()
                                                    .label(self.t("settings-tracker-format-dedupe"))
                                                    .accessibility_label(
                                                        self.t(
                                                            "settings-tracker-format-dedupe-aria",
                                                        ),
                                                    )
                                                    .disabled(pending || !has_list_text)
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.format_and_dedupe_tracker_list(
                                                                window, cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .child(
                                                KitButton::new("clear-tracker-list")
                                                    .ghost()
                                                    .small()
                                                    .compact()
                                                    .icon(gpui_kit::component::Icon::new(
                                                        IconName::Trash2,
                                                    ))
                                                    .label(self.t("settings-tracker-clear"))
                                                    .accessibility_label(
                                                        self.t("settings-tracker-clear-aria"),
                                                    )
                                                    .disabled(pending || !has_list_text)
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.clear_tracker_list_text(
                                                                window, cx,
                                                            );
                                                        },
                                                    )),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .id("tracker-list-input-container")
                                    .relative()
                                    .w_full()
                                    .child(
                                        Textarea::new(&self.settings_inputs.tracker_list_text)
                                            .h(px(input_height))
                                            .font_family(mono_font_family),
                                    )
                                    .child(
                                        resize_handle("tracker-list-resize-grip", Axis::Vertical)
                                            .inside(HandleEdge::Trailing)
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(
                                                    move |this, e: &MouseDownEvent, _window, cx| {
                                                        if e.click_count == 2 {
                                                            this.tracker_resize_drag_origin = None;
                                                            this.tracker_list_input_height =
                                                                DEFAULT_TRACKER_LIST_INPUT_HEIGHT;
                                                            cx.notify();
                                                        } else {
                                                            this.tracker_resize_drag_origin =
                                                                Some((
                                                                    e.position.y,
                                                                    this.tracker_list_input_height,
                                                                ));
                                                        }
                                                    },
                                                ),
                                            )
                                            .on_drag(
                                                ResizeTrackerListInput,
                                                move |drag, _, window, cx| {
                                                    let _ = resize_panel.update(cx, |this, _| {
                                                        if this.tracker_resize_drag_origin.is_none()
                                                        {
                                                            this.tracker_resize_drag_origin =
                                                                Some((
                                                                    window.mouse_position().y,
                                                                    this.tracker_list_input_height,
                                                                ));
                                                        }
                                                    });
                                                    cx.new(|_| drag.clone())
                                                },
                                            ),
                                    ),
                            ),
                    )
                    .when(has_diagnostics, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(colors.warning)
                                .child(self.t_args(
                                    "settings-tracker-list-diagnostics",
                                    &[
                                        (
                                            "duplicates",
                                            FluentValue::from(parsed.duplicate_count as i64),
                                        ),
                                        ("invalid", FluentValue::from(parsed.invalid_count as i64)),
                                        (
                                            "truncated",
                                            FluentValue::from(parsed.truncated_count as i64),
                                        ),
                                    ],
                                )),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.text_muted)
                            .child(self.t("settings-tracker-list-hint")),
                    ),
            )
    }
}
