//! Settings `about` section logic and rendering for `SettingsPanelView`.

use super::*;

impl SettingsPanelView {
    #[cfg(test)]
    pub(crate) fn render_settings_about(&mut self, cx: &mut Context<Self>) -> Div {
        let mut container = div().flex().flex_col().gap_4();
        for (_, section) in self.render_settings_about_sections(cx) {
            container = container.child(section);
        }
        container
    }

    pub(super) fn render_settings_about_sections(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(SettingsSectionId, Div)> {
        let colors = self.theme.colors;
        let app_title = self.t("settings-about-app");
        let name_label = self.t("settings-about-name");
        let version_label = self.t("settings-about-version");
        let authors_label = self.t("settings-about-authors");
        let description_label = self.t("settings-about-description");
        let description_value = self.t("settings-about-description-value");
        let runtime_title = self.t("settings-about-runtime");
        let platform_label = self.t("settings-about-platform");
        let aria2_label = self.t("settings-about-aria2-version");
        let transfer_title = self.t("settings-transfer-title");
        let settings_export_label = self.t("settings-export");
        let settings_export_description = self.t("settings-export-description");
        let settings_export_aria = self.t("settings-export-aria");
        let settings_import_label = self.t("settings-import");
        let settings_import_description = self.t("settings-import-description");
        let settings_import_aria = self.t("settings-import-aria");
        let diagnostics_title = self.t("settings-diagnostics-title");
        let diagnostics_label = self.t("settings-diagnostics-export");
        let diagnostics_description = self.t("settings-diagnostics-description");
        let diagnostics_aria = self.t("settings-diagnostics-export-aria");
        let aria2_version = {
            let version = self.aria2_version.trim();
            if version.is_empty() {
                self.t("settings-about-aria2-unknown")
            } else {
                version.to_owned()
            }
        };
        let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        let authors = env!("CARGO_PKG_AUTHORS");
        let authors = if authors.is_empty() {
            "AriaDeck contributors"
        } else {
            authors
        };
        let diagnostic_button = KitButton::new("export-diagnostics")
            .icon(gpui_kit::component::Icon::new(IconName::Download))
            .label(diagnostics_label.clone())
            .accessibility_label(diagnostics_aria)
            .on_click(cx.listener(|_this, _, _, cx| {
                cx.emit(SettingsPanelEvent::ExportDiagnostics);
            }));
        let transfer_pending = self.is_pending();
        let settings_export_button = KitButton::new("export-settings")
            .icon(gpui_kit::component::Icon::new(IconName::Download))
            .label(settings_export_label.clone())
            .accessibility_label(settings_export_aria)
            .disabled(transfer_pending)
            .on_click(cx.listener(|_this, _, _, cx| {
                cx.emit(SettingsPanelEvent::ExportSettings);
            }));
        let settings_import_button = KitButton::new("import-settings")
            .icon(gpui_kit::component::Icon::new(IconName::ArrowUp))
            .label(settings_import_label.clone())
            .accessibility_label(settings_import_aria)
            .disabled(transfer_pending)
            .on_click(cx.listener(|_this, _, _, cx| {
                cx.emit(SettingsPanelEvent::ImportSettings);
            }));
        let update_check_button = KitButton::new("check-for-updates")
            .icon(gpui_kit::component::Icon::new(IconName::RefreshCw))
            .label(self.t("settings-update-check"))
            .loading(matches!(
                self.update_status,
                crate::UpdateStatusView::Checking
            ))
            .disabled(
                !self.update_enabled
                    || matches!(
                        self.update_status,
                        crate::UpdateStatusView::Checking
                            | crate::UpdateStatusView::Downloading { .. }
                            | crate::UpdateStatusView::Downloaded { .. }
                    ),
            )
            .on_click(cx.listener(|_this, _, _, cx| {
                cx.emit(SettingsPanelEvent::CheckForUpdates);
            }));
        let update_info = match &self.update_status {
            crate::UpdateStatusView::Disabled => self.t("settings-update-disabled"),
            crate::UpdateStatusView::Checking => self.t("settings-update-checking"),
            crate::UpdateStatusView::Current => self.t("settings-update-current"),
            crate::UpdateStatusView::Downloading {
                downloaded_bytes,
                total_bytes: Some(total),
                ..
            } if *total > 0 => {
                let percent =
                    ((*downloaded_bytes as f64 / *total as f64) * 100.0).clamp(0.0, 100.0) as u64;
                self.t_args(
                    "settings-update-download-progress",
                    &[
                        (
                            "downloaded",
                            FluentValue::from(crate::format_bytes(*downloaded_bytes)),
                        ),
                        ("total", FluentValue::from(crate::format_bytes(*total))),
                        ("percent", FluentValue::from(percent.to_string())),
                    ],
                )
            }
            crate::UpdateStatusView::Downloading { .. } => self.t("settings-update-downloading"),
            crate::UpdateStatusView::Downloaded { .. } => self.t("settings-update-downloaded"),
            crate::UpdateStatusView::Failed(_) => self.t("settings-update-failed"),
            crate::UpdateStatusView::Available { version, .. } => self.t_args(
                "settings-update-available",
                &[("version", FluentValue::from(version.as_str()))],
            ),
        };
        let mut update_actions = div()
            .debug_selector(|| "about-update-actions".to_string())
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap_2()
            .child(update_check_button);
        match &self.update_status {
            crate::UpdateStatusView::Available {
                installer_available: true,
                ..
            } if !self.update_portable => {
                update_actions = update_actions.child(
                    KitButton::new("download-update-installer")
                        .primary()
                        .icon(gpui_kit::component::Icon::new(IconName::Download))
                        .label(self.t("settings-update-download-install"))
                        .on_click(cx.listener(|_this, _, _, cx| {
                            cx.emit(SettingsPanelEvent::DownloadUpdate);
                        })),
                );
            }
            crate::UpdateStatusView::Downloaded { .. } if !self.update_portable => {
                update_actions = update_actions.child(
                    KitButton::new("install-update")
                        .primary()
                        .icon(gpui_kit::component::Icon::new(IconName::Check))
                        .label(self.t("settings-update-install"))
                        .on_click(cx.listener(|_this, _, _, cx| {
                            cx.emit(SettingsPanelEvent::InstallUpdate);
                        })),
                );
            }
            _ => {}
        }

        let update_details = match &self.update_status {
            crate::UpdateStatusView::Downloading {
                downloaded_bytes,
                total_bytes,
                ..
            } => {
                let (percent, indeterminate) = match total_bytes {
                    Some(total) if *total > 0 => (
                        ((*downloaded_bytes as f32 / *total as f32).clamp(0.0, 1.0)) * 100.0,
                        false,
                    ),
                    _ => (0.0, true),
                };
                Some(
                    div()
                        .id("update-download-details")
                        .debug_selector(|| "about-update-download-details".to_string())
                        .w_full()
                        .py_3()
                        .border_b_1()
                        .border_color(colors.border)
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            KitProgress::new("update-download-progress")
                                .value(percent)
                                .loading(indeterminate)
                                .xsmall()
                                .color(colors.progress_download),
                        )
                        .into_any_element(),
                )
            }
            crate::UpdateStatusView::Available {
                title,
                notes,
                release_url,
                ..
            } => {
                let has_notes = !notes.trim().is_empty();
                Some(
                    div()
                        .id("update-available-details")
                        .debug_selector(|| "about-update-available-details".to_string())
                        .w_full()
                        .mt_3()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.surface)
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors.text_primary)
                                        .child(title.clone()),
                                )
                                .child(
                                    Link::new("open-release-page")
                                        .flex_none()
                                        .text_xs()
                                        .href(release_url.clone())
                                        .child(self.t("settings-update-open-release")),
                                ),
                        )
                        .when(has_notes, |card| {
                            card.child(
                                div()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(colors.text_muted)
                                    .child(notes.clone()),
                            )
                        })
                        .into_any_element(),
                )
            }
            crate::UpdateStatusView::Failed(error) => Some(
                div()
                    .id("update-error-details")
                    .debug_selector(|| "about-update-error-details".to_string())
                    .w_full()
                    .mt_3()
                    .child(Alert::error("update-check-error", error.clone()).xsmall())
                    .into_any_element(),
            ),
            _ => None,
        };

        let mut sections = vec![
            (
                SettingsSectionId::AboutApp,
                settings_section_owned(app_title, colors)
                    .child(settings_section_info_row_owned(
                        name_label, "AriaDeck", colors,
                    ))
                    .child(settings_section_info_row_owned(
                        version_label,
                        crate::app_version(),
                        colors,
                    ))
                    .child(settings_section_info_row_owned(
                        description_label,
                        description_value,
                        colors,
                    ))
                    .child(settings_section_info_row_owned(
                        authors_label,
                        authors,
                        colors,
                    )),
            ),
            (
                SettingsSectionId::AboutRuntime,
                settings_section_owned(runtime_title, colors)
                    .child(settings_section_info_row_owned(
                        platform_label,
                        platform,
                        colors,
                    ))
                    .child(settings_section_info_row_owned(
                        aria2_label,
                        aria2_version,
                        colors,
                    )),
            ),
        ];
        if self.update_enabled {
            let mut section = settings_section_owned(self.t("settings-update-title"), colors)
                .child(
                    settings_section_row_owned(
                        self.t("settings-update-status"),
                        Some(update_info),
                        update_actions,
                        colors,
                    )
                    .debug_selector(|| "about-update-status-row".to_string()),
                );
            if let Some(details) = update_details {
                section = section.child(details);
            }
            sections.push((SettingsSectionId::AboutUpdates, section));
        }
        sections.push((
            SettingsSectionId::SettingsTransfer,
            settings_section_owned(transfer_title, colors)
                .child(settings_section_row_owned(
                    settings_export_label,
                    Some(settings_export_description),
                    settings_export_button,
                    colors,
                ))
                .child(settings_section_row_owned(
                    settings_import_label,
                    Some(settings_import_description),
                    settings_import_button,
                    colors,
                )),
        ));
        sections.push((
            SettingsSectionId::Diagnostics,
            settings_section_owned(diagnostics_title, colors).child(settings_section_row_owned(
                diagnostics_label,
                Some(diagnostics_description),
                diagnostic_button,
                colors,
            )),
        ));
        sections
    }
}
