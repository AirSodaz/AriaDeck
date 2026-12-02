//! Rendering for `AddDownloadDialogView`.

use ariadeck_i18n::FluentValue;

use super::*;

impl AddDownloadDialogView {
    fn render_category_picker(
        &self,
        links: &[AddDownloadSourceView],
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = self.theme.colors;
        let pending = self.is_busy();
        if self.categories.is_empty() {
            return div();
        }
        let metadata_name = self.metadata_files.first().and_then(|file| {
            file.path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        });
        let probed_name = self
            .probed_metadata_for_sources(links)
            .and_then(|meta| meta.resolved_filename.as_deref());
        let hint = probed_name
            .map(str::to_owned)
            .or_else(|| filename_hint_for_add(links, metadata_name.as_deref()));
        let auto_id = resolve_add_category_id(&self.categories, None, hint.as_deref());
        let auto_name = auto_id
            .as_deref()
            .and_then(|id| {
                self.categories
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
            })
            .unwrap_or_else(|| self.t("dialog-add-category-auto"));
        let selected = self.category_id.clone();
        let label = self.t("dialog-add-category");
        let auto_display = category_display_name(&auto_name, &self.translator);
        let auto_label = self.t_args(
            "dialog-add-category-auto-named",
            &[("name", FluentValue::from(auto_display.as_str()))],
        );
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .child(div().text_xs().text_color(colors.text_muted).child(label))
            .child({
                let mut button = KitButton::new("add-category-auto")
                    .small()
                    .compact()
                    .label(auto_label)
                    .disabled(pending)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_category(None, cx);
                    }));
                if selected.is_none() {
                    button = button.primary();
                }
                button
            });
        for category in &self.categories {
            let id = category.id.clone();
            let is_selected = selected.as_deref() == Some(id.as_str());
            let display_name = category_display_name(&category.name, &self.translator);
            row = row.child({
                let mut button = KitButton::new(SharedString::from(format!("add-category-{id}")))
                    .small()
                    .compact()
                    .label(display_name)
                    .disabled(pending)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_category(Some(id.clone()), cx);
                    }));
                if is_selected {
                    button = button.primary();
                }
                button
            });
        }
        row
    }

    fn render_advanced_section(
        &self,
        pending: bool,
        preset_names: Vec<String>,
        colors: crate::ThemeColors,
        cx: &mut Context<Self>,
    ) -> Collapsible {
        let open = self.advanced_open;
        let trigger = div()
            .id("add-download-advanced-toggle")
            .role(Role::Button)
            .aria_label(if open {
                self.t("dialog-add-hide-advanced-aria")
            } else {
                self.t("dialog-add-show-advanced-aria")
            })
            .aria_expanded(open)
            .focusable()
            .tab_stop(true)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .focus_visible(|style| style.border_color(colors.focus_ring))
            .bg(colors.elevated_surface)
            .px_3()
            .py_2()
            .hover(|style| style.bg(colors.surface_hover))
            .active(|style| style.bg(colors.surface_active))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if is_activation_key(event) {
                    cx.stop_propagation();
                    this.toggle_advanced(cx);
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_advanced(cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.text_secondary)
                            .child(self.t("ui-advanced-options")),
                    )
                    .when(!preset_names.is_empty(), |row| {
                        let label = self.t_args(
                            "dialog-add-preset-matched",
                            &[("name", FluentValue::from(preset_names.join(", ")))],
                        );
                        row.child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(with_alpha(colors.accent, 0.12))
                                .text_color(colors.accent)
                                .child(label),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child(if open {
                        self.t("dialog-add-hide-advanced")
                    } else {
                        self.t("dialog-add-show-advanced")
                    })
                    .child(
                        Icon::new(if open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .size(IconSize::XSmall),
                    ),
            );
        let body = div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_2()
            .child(
                div()
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child(self.t("dialog-add-advanced-hint")),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        settings_labeled_input(
                            self.t("dialog-add-referer"),
                            &self.add_inputs.referer,
                            colors,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        settings_labeled_input(
                            self.t("dialog-add-user-agent"),
                            &self.add_inputs.user_agent,
                            colors,
                        )
                        .flex_1()
                        .min_w_0(),
                    ),
            )
            .child(settings_labeled_input(
                self.t("dialog-add-custom-headers"),
                &self.add_inputs.headers,
                colors,
            ))
            .child(settings_labeled_input(
                self.t("dialog-add-cookie"),
                &self.add_inputs.cookie,
                colors,
            ))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        settings_labeled_input(
                            self.t("dialog-add-http-username"),
                            &self.add_inputs.http_user,
                            colors,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        settings_labeled_input(
                            self.t("dialog-add-http-password"),
                            &self.add_inputs.http_passwd,
                            colors,
                        )
                        .flex_1()
                        .min_w_0(),
                    ),
            )
            .child(settings_labeled_input(
                self.t("dialog-add-checksum"),
                &self.add_inputs.checksum,
                colors,
            ))
            .when(pending, |element| element);

        Collapsible::new()
            .motion_id("add-download-advanced")
            .open(open)
            .child(trigger)
            .content(body)
    }

    fn render_metadata_file_picker(
        &self,
        pending: bool,
        preview_pending: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = self.theme.colors;
        let rows = self
            .metadata_files
            .iter()
            .enumerate()
            .map(|(index, preview)| {
                self.render_metadata_source_row(index, preview, pending, colors, cx)
            })
            .collect::<Vec<_>>();
        let count = self.metadata_files.len();
        let active_index = self.active_metadata_file;
        let active_summary = active_index
            .and_then(|index| self.metadata_files.get(index))
            .map(|preview| self.localized_metadata_selection_summary(preview));
        let active_file_count = active_index
            .and_then(|index| self.metadata_files.get(index))
            .map_or(0, |preview| preview.files.len());
        let active_selection_state = active_index
            .and_then(|index| self.metadata_files.get(index))
            .map_or(Toggled::False, metadata_selection_state);
        let active_selection_icon = match active_selection_state {
            Toggled::False => IconName::Square,
            Toggled::True => IconName::SquareCheckBig,
            Toggled::Mixed => IconName::SquareMinus,
        };
        let file_list = active_index.and_then(|preview_index| {
            self.render_metadata_preview_list(preview_index, active_file_count, pending, colors, cx)
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.render_metadata_drop_target(count, pending, preview_pending, colors, cx))
            .when(!rows.is_empty(), |element| {
                let metadata_source_scroll = self.metadata_source_scroll.clone();
                element.child(
                    div()
                        .relative()
                        .max_h(px(112.0))
                        .overflow_hidden()
                        .border_1()
                        .border_color(colors.border)
                        .rounded_md()
                        .child(
                            div()
                                .id("metadata-file-list")
                                .role(Role::List)
                                .aria_label(self.t("dialog-add-selected-files-aria"))
                                .max_h(px(112.0))
                                .overflow_y_scroll()
                                .track_scroll(&metadata_source_scroll)
                                .children(rows),
                        )
                        .vertical_scrollbar(&metadata_source_scroll),
                )
            })
            .when_some(active_summary, |element, summary| {
                element
                    .child(
                        div()
                            .h(px(36.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .id("toggle-all-metadata-files")
                                    .role(Role::CheckBox)
                                    .aria_toggled(active_selection_state)
                                    .aria_label(match active_selection_state {
                                        Toggled::True => self.t("dialog-add-clear-file-selection"),
                                        Toggled::False | Toggled::Mixed => self.t("select-all"),
                                    })
                                    .focusable()
                                    .tab_stop(!pending)
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .focus_visible(|style| style.border_color(colors.focus_ring))
                                    .rounded_sm()
                                    .px_1p5()
                                    .py_0p5()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .hover(|style| style.bg(colors.surface_hover))
                                    .active(|style| style.bg(colors.surface_active))
                                    .on_key_down(cx.listener(
                                        move |this, event: &gpui::KeyDownEvent, _, cx| {
                                            if is_activation_key(event)
                                                && let Some(index) = active_index
                                            {
                                                cx.stop_propagation();
                                                this.toggle_all_metadata_file_entries(index, cx);
                                            }
                                        },
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(index) = active_index {
                                            this.toggle_all_metadata_file_entries(index, cx);
                                        }
                                    }))
                                    .child(
                                        Icon::new(active_selection_icon)
                                            .size(IconSize::Small)
                                            .color(colors.accent),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(colors.text_secondary)
                                            .child(self.t("ui-files")),
                                    ),
                            )
                            .child(
                                div()
                                    .font_features(tabular_numbers())
                                    .text_xs()
                                    .text_color(colors.text_muted)
                                    .child(summary),
                            ),
                    )
                    .when_some(file_list, |element, list| element.child(list))
            })
            .into_any_element()
    }

    fn render_metadata_drop_target(
        &self,
        count: usize,
        pending: bool,
        preview_pending: bool,
        colors: crate::ThemeColors,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id("metadata-file-drop-target")
            .role(Role::Group)
            .aria_label(self.t("dialog-add-drop-target-aria"))
            .min_h(px(82.0))
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .p_3()
            .border_1()
            .border_color(colors.border)
            .rounded_md()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Inbox)
                            .size(IconSize::Medium)
                            .color(colors.text_muted),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(self.t("ui-torrent-metalink-files"))
                            .child(div().text_xs().text_color(colors.text_muted).child(
                                if preview_pending {
                                    self.t("dialog-add-reading-metadata")
                                } else {
                                    self.t_count(
                                        "dialog-add-sources-ready",
                                        u64::try_from(count).unwrap_or(u64::MAX),
                                    )
                                },
                            )),
                    ),
            )
            .child(
                KitButton::new("choose-metadata-files")
                    .icon(gpui_kit::component::Icon::new(IconName::FolderDown))
                    .label(self.t("dialog-add-choose-metadata"))
                    .accessibility_label(self.t("dialog-add-choose-files-aria"))
                    .disabled(pending)
                    .loading(preview_pending)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.choose_metadata_files(window, cx);
                    })),
            )
    }

    fn render_metadata_source_row(
        &self,
        index: usize,
        preview: &AddDownloadMetadataPreviewView,
        pending: bool,
        colors: crate::ThemeColors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.active_metadata_file == Some(index);
        let name = preview.path.file_name().map_or_else(
            || preview.path.display().to_string(),
            |name| name.to_string_lossy().into(),
        );
        let full_path = preview.path.display().to_string();
        let kind_label = self.t(preview.kind.message_key());
        let selected = preview.selected_file_indices.len();
        let total = preview.files.len();
        let row_aria = self.t_args(
            "dialog-add-metadata-row-aria",
            &[
                ("kind", FluentValue::from(kind_label.clone())),
                ("name", FluentValue::from(name.clone())),
                ("selected", FluentValue::from(fluent_number(selected))),
                ("total", FluentValue::from(fluent_number(total))),
            ],
        );
        let row_summary = self.t_args(
            "dialog-add-metadata-row-summary",
            &[
                ("kind", FluentValue::from(kind_label.clone())),
                ("selected", FluentValue::from(fluent_number(selected))),
                ("total", FluentValue::from(fluent_number(total))),
                ("path", FluentValue::from(full_path)),
            ],
        );
        let row_key = metadata_path_key(&preview.path);
        let row_id = stable_id("metadata-file", &row_key);
        let remove_id = stable_id("remove-metadata-file", &row_key);
        let remove_aria = self.t_args(
            "dialog-add-remove-kind-aria",
            &[("kind", FluentValue::from(kind_label))],
        );
        div()
            .id(row_id)
            .role(Role::ListItem)
            .aria_label(row_aria)
            .focusable()
            .tab_stop(!pending)
            .border_1()
            .border_color(if active { colors.accent } else { colors.border })
            .focus_visible(|style| style.border_color(colors.focus_ring))
            .h(px(48.0))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .bg(if active {
                colors.surface_active
            } else {
                colors.surface
            })
            .hover(|style| style.bg(colors.surface_hover))
            .active(|style| style.bg(colors.surface_active))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                if is_activation_key(event) {
                    cx.stop_propagation();
                    this.select_metadata_file(index, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_metadata_file(index, cx);
            }))
            .child(
                Icon::new(IconName::Download)
                    .size(IconSize::Small)
                    .color(if active {
                        colors.accent
                    } else {
                        colors.text_muted
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().text_sm().child(name))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(colors.text_muted)
                            .child(row_summary),
                    ),
            )
            .child(
                KitButton::new(remove_id)
                    .ghost()
                    .small()
                    .compact()
                    .icon(gpui_kit::component::Icon::new(IconName::X))
                    .accessibility_label(remove_aria)
                    .disabled(pending)
                    .tooltip(self.t("dialog-add-remove-file"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_metadata_file(index, cx);
                    })),
            )
            .into_any_element()
    }

    fn render_metadata_preview_list(
        &self,
        preview_index: usize,
        active_file_count: usize,
        pending: bool,
        colors: crate::ThemeColors,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let preview_key = self
            .metadata_files
            .get(preview_index)
            .map(|preview| metadata_path_key(&preview.path))?;
        let list_id = stable_id("metadata-preview-files", &preview_key);
        Some(
            div()
                .relative()
                .h(px(220.0))
                .min_h_0()
                .min_w_0()
                .overflow_hidden()
                .child(
                    uniform_list(
                        list_id,
                        active_file_count,
                        cx.processor(move |this, range: Range<usize>, _window, cx| {
                            let colors = this.theme.colors;
                            let Some(preview) = this.metadata_files.get(preview_index) else {
                                return Vec::new();
                            };
                            let preview_key = metadata_path_key(&preview.path);
                            range
                                .filter_map(|position| {
                                    let file = preview.files.get(position)?.clone();
                                    let selected = preview
                                        .selected_file_indices
                                        .binary_search(&file.index)
                                        .is_ok();
                                    Some(this.render_metadata_preview_file_row(
                                        file,
                                        MetadataPreviewRowContext {
                                            preview_index,
                                            preview_key: &preview_key,
                                            position,
                                            active_file_count,
                                            selected,
                                            pending,
                                            colors,
                                        },
                                        cx,
                                    ))
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&self.metadata_file_scroll)
                    .size_full(),
                )
                .vertical_scrollbar(&self.metadata_file_scroll)
                .border_1()
                .border_color(colors.border)
                .rounded_md()
                .into_any_element(),
        )
    }

    fn render_metadata_preview_file_row(
        &self,
        file: crate::AddDownloadMetadataFileView,
        row: MetadataPreviewRowContext<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let MetadataPreviewRowContext {
            preview_index,
            preview_key,
            position,
            active_file_count,
            selected,
            pending,
            colors,
        } = row;
        let file_index = file.index;
        let size_label = file
            .length
            .map_or_else(|| self.t("dialog-add-size-unknown"), format_bytes);
        let row_aria = self.t_args(
            "dialog-add-file-row-aria",
            &[
                ("index", FluentValue::from(i64::from(file_index))),
                ("path", FluentValue::from(file.path.as_str())),
                ("size", FluentValue::from(size_label.as_str())),
            ],
        );
        div()
            .id(stable_id(
                "metadata-preview-file",
                &format!("{preview_key}:{file_index}"),
            ))
            .role(Role::CheckBox)
            .aria_position_in_set(position + 1)
            .aria_size_of_set(active_file_count)
            .aria_toggled(if selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .aria_label(row_aria)
            .focusable()
            .tab_stop(!pending)
            .relative()
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(|style| style.border_color(colors.focus_ring))
            .h(px(40.0))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .hover(|style| style.bg(colors.surface_hover))
            .active(|style| style.bg(colors.surface_active))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                if is_activation_key(event) {
                    cx.stop_propagation();
                    this.toggle_metadata_file_entry(preview_index, file_index, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_metadata_file_entry(preview_index, file_index, cx);
            }))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(1.0))
                    .bg(colors.border),
            )
            .child(
                div()
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        Checkbox::new(stable_id(
                            "metadata-preview-file-check",
                            &format!("{preview_key}:{file_index}"),
                        ))
                        .checked(selected)
                        .disabled(pending)
                        .tab_stop(false)
                        .on_change(cx.listener(move |this, _, _, cx| {
                            this.toggle_metadata_file_entry(preview_index, file_index, cx);
                        })),
                    ),
            )
            .child(
                div()
                    .w(px(34.0))
                    .flex_none()
                    .font_features(tabular_numbers())
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child(file_index.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::new(file_type_icon(&file.path))
                            .size(IconSize::Small)
                            .color(colors.text_muted),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(colors.text_secondary)
                            .child(file.path),
                    ),
            )
            .child(
                div()
                    .w(px(84.0))
                    .flex_none()
                    .text_right()
                    .font_features(tabular_numbers())
                    .text_xs()
                    .text_color(colors.text_muted)
                    .child(size_label),
            )
            .into_any_element()
    }

    fn localized_metadata_selection_summary(
        &self,
        preview: &AddDownloadMetadataPreviewView,
    ) -> String {
        let mut known_bytes = 0_u64;
        let mut unknown_sizes = 0_usize;
        for file in &preview.files {
            if preview
                .selected_file_indices
                .binary_search(&file.index)
                .is_ok()
            {
                if let Some(length) = file.length {
                    known_bytes = known_bytes.saturating_add(length);
                } else {
                    unknown_sizes = unknown_sizes.saturating_add(1);
                }
            }
        }

        let selected = fluent_number(preview.selected_file_indices.len());
        let total = fluent_number(preview.files.len());
        let size = format_bytes(known_bytes);
        if unknown_sizes == 0 {
            self.t_args(
                "dialog-add-selection-summary",
                &[
                    ("selected", FluentValue::from(selected)),
                    ("total", FluentValue::from(total)),
                    ("size", FluentValue::from(size)),
                ],
            )
        } else {
            self.t_args(
                "dialog-add-selection-summary-with-unknown",
                &[
                    ("selected", FluentValue::from(selected)),
                    ("total", FluentValue::from(total)),
                    ("size", FluentValue::from(size)),
                    ("unknown", FluentValue::from(fluent_number(unknown_sizes))),
                ],
            )
        }
    }

    fn localized_add_source_label(&self, source: &AddDownloadSourceView) -> String {
        match source {
            AddDownloadSourceView::Uri { line, uri } => self.t_args(
                "dialog-add-source-uri",
                &[
                    ("line", FluentValue::from(fluent_number(*line))),
                    (
                        "source",
                        FluentValue::from(ariadeck_domain::redact_source_uri(uri)),
                    ),
                ],
            ),
            AddDownloadSourceView::MetadataFile { path, kind, .. } => {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |name| name.to_string_lossy().into(),
                );
                self.t_args(
                    "dialog-add-source-metadata",
                    &[
                        ("kind", FluentValue::from(self.t(kind.message_key()))),
                        ("name", FluentValue::from(name)),
                    ],
                )
            }
        }
    }

    fn render_result_list(&self, colors: crate::ThemeColors) -> Div {
        let rows = self
            .results
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let source_label = item
                    .sources
                    .iter()
                    .map(|source| self.localized_add_source_label(source))
                    .collect::<Vec<_>>()
                    .join("  |  ");
                let (icon, label, color) = match &item.outcome {
                    CommandOutcomeView::Success { tasks } => (
                        IconName::CircleCheck,
                        match tasks.as_slice() {
                            [] => self.t("dialog-add-result-accepted"),
                            [task] => self.t_args(
                                "dialog-add-result-accepted-gid",
                                &[("gid", FluentValue::from(task.gid.clone()))],
                            ),
                            tasks => self.t_count(
                                "dialog-add-result-accepted-tasks",
                                u64::try_from(tasks.len()).unwrap_or(u64::MAX),
                            ),
                        },
                        colors.success,
                    ),
                    CommandOutcomeView::Failure(error) if error.outcome_unknown() => {
                        (IconName::TriangleAlert, self.te(error), colors.warning)
                    }
                    CommandOutcomeView::Failure(error) => {
                        (IconName::CircleAlert, self.te(error), colors.danger)
                    }
                };
                let result_key = item
                    .sources
                    .iter()
                    .map(|source| match source {
                        AddDownloadSourceView::Uri { line, uri } => format!("uri:{line}:{uri}"),
                        AddDownloadSourceView::MetadataFile {
                            path,
                            content_sha256,
                            ..
                        } => format!("meta:{content_sha256}:{}", metadata_path_key(path)),
                    })
                    .collect::<Vec<_>>()
                    .join("|");
                let result_id = if result_key.is_empty() {
                    SharedString::from(format!("add-result-{index}"))
                } else {
                    stable_id("add-result", &format!("{result_key}:{index}"))
                };
                div()
                    .id(result_id)
                    .role(Role::ListItem)
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(Icon::new(icon).size(IconSize::XSmall).color(color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().truncate().text_xs().child(source_label))
                            .child(div().text_xs().text_color(color).child(label)),
                    )
            })
            .collect::<Vec<_>>();
        let results_scroll = self.results_scroll.clone();
        div()
            .relative()
            .max_h(px(220.0))
            .overflow_hidden()
            .border_1()
            .border_color(colors.border)
            .rounded_md()
            .child(
                div()
                    .id("add-download-results")
                    .role(Role::List)
                    .aria_label(self.t("dialog-add-results-aria"))
                    .max_h(px(220.0))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .overflow_y_scroll()
                    .track_scroll(&results_scroll)
                    .children(rows),
            )
            .vertical_scrollbar(&results_scroll)
    }
}

impl Render for AddDownloadDialogView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.theme.colors;
        let add_pending = self.pending.is_some();
        let preview_pending = self.preview_pending.is_some();
        let pending = add_pending || preview_pending;
        let error = self.error.clone();
        let sources = parse_add_download_sources(self.add_input.read(cx).value().as_ref());
        let input_mode = self.input_mode;
        let mode = self.mode;
        let file_conflict = self.file_conflict;
        let dialog = cx.entity().downgrade();
        let input_dialog = dialog.clone();
        let mode_dialog = dialog.clone();
        let conflict_dialog = dialog.clone();
        let resize_drag_dialog = dialog;
        let input_mode_control = SegmentedControl::new(
            "add-download-input-mode",
            [
                Segment::new(self.t(AddDownloadInputModeView::Links.message_key()))
                    .icon(IconName::Link),
                Segment::new(self.t(AddDownloadInputModeView::MetadataFiles.message_key()))
                    .icon(IconName::FolderArchive),
            ],
            usize::from(input_mode == AddDownloadInputModeView::MetadataFiles),
            self.theme,
        )
        .aria_label(self.t("dialog-add-input-type-aria"))
        .disabled(pending)
        .on_select(move |index, _window, cx| {
            let mode = if index == 0 {
                AddDownloadInputModeView::Links
            } else {
                AddDownloadInputModeView::MetadataFiles
            };
            input_dialog
                .update(cx, |this, cx| this.set_input_mode(mode, cx))
                .ok();
        });
        let mode_control = SegmentedControl::new(
            "add-download-mode",
            [
                Segment::new(self.t(AddDownloadModeView::SeparateTasks.message_key())),
                Segment::new(self.t(AddDownloadModeView::Mirrors.message_key())),
            ],
            usize::from(mode == AddDownloadModeView::Mirrors),
            self.theme,
        )
        .aria_label(self.t("dialog-add-mode-aria"))
        .disabled(pending)
        .on_select(move |index, _window, cx| {
            let mode = if index == 0 {
                AddDownloadModeView::SeparateTasks
            } else {
                AddDownloadModeView::Mirrors
            };
            mode_dialog
                .update(cx, |this, cx| this.set_mode(mode, cx))
                .ok();
        });
        let conflict_control = SegmentedControl::new(
            "add-download-file-conflict",
            [
                Segment::new(self.t(FileConflictPolicyView::AutoRename.message_key())),
                Segment::new(self.t(FileConflictPolicyView::Reject.message_key())),
                Segment::new(self.t(FileConflictPolicyView::Overwrite.message_key())),
            ],
            match file_conflict {
                FileConflictPolicyView::AutoRename => 0,
                FileConflictPolicyView::Reject => 1,
                FileConflictPolicyView::Overwrite => 2,
            },
            self.theme,
        )
        .aria_label(self.t("dialog-add-file-conflict-aria"))
        .disabled(pending)
        .on_select(move |index, _window, cx| {
            let policy = match index {
                0 => FileConflictPolicyView::AutoRename,
                1 => FileConflictPolicyView::Reject,
                _ => FileConflictPolicyView::Overwrite,
            };
            conflict_dialog
                .update(cx, |this, cx| {
                    this.set_file_conflict_policy(policy, cx);
                })
                .ok();
        });
        let category_picker = self.render_category_picker(&sources, cx);
        let single_http_uri = self.single_http_uri_from_sources(&sources);
        let matched_preset_names = self
            .matched_preset_for_sources(&sources)
            .map(|m| m.preset_names)
            .unwrap_or_default();
        let matched_mirror = single_http_uri
            .as_deref()
            .and_then(|uri| self.matched_mirror_for_uri(uri));
        let probed_meta = self.probed_metadata_for_sources(&sources).cloned();
        let probing = self.probe_pending.is_some();
        let probe_error = self.probe_error.clone();
        let links_input_height = self.links_input_height;
        let mono_font_family = cx.theme().mono_font_family.clone();
        let reduced_motion = crate::accessibility::is_reduced_motion(cx);
        let mode_section = match input_mode {
            AddDownloadInputModeView::Links => animate_fade_settle(
                div()
                    .id("add-download-mode-links")
                    .flex()
                    .flex_col()
                    .gap_2()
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
                                    .child(self.t("dialog-add-url-or-magnet")),
                            )
                            .when(single_http_uri.is_some(), |row| {
                                row.child(
                                    KitButton::new("probe-download-url")
                                        .small()
                                        .compact()
                                        .icon(gpui_kit::component::Icon::new(IconName::ScanSearch))
                                        .label(if probing {
                                            self.t("dialog-add-probing")
                                        } else {
                                            self.t("dialog-add-probe")
                                        })
                                        .disabled(pending || probing)
                                        .loading(probing)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.trigger_probe(cx);
                                        })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("links-input-container")
                            .debug_selector(|| "links-input-container".to_string())
                            .relative()
                            .w_full()
                            .child(
                                Textarea::new(&self.add_input)
                                    .h(px(links_input_height))
                                    .font_family(mono_font_family),
                            )
                            .child(
                                resize_handle("links-input-resize-grip", Axis::Vertical)
                                    .debug_selector(|| "links-input-resize-grip".to_string())
                                    .inside(HandleEdge::Trailing)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(
                                            move |this, e: &MouseDownEvent, _window, cx| {
                                                if e.click_count == 2 {
                                                    this.resize_drag_origin = None;
                                                    this.links_input_height =
                                                        DEFAULT_LINKS_INPUT_HEIGHT;
                                                    cx.emit(
                                                        AddDownloadDialogEvent::LinksInputHeightChanged(
                                                            DEFAULT_LINKS_INPUT_HEIGHT,
                                                        ),
                                                    );
                                                    cx.notify();
                                                } else {
                                                    this.resize_drag_origin = Some((
                                                        e.position.y,
                                                        this.links_input_height,
                                                    ));
                                                }
                                            },
                                        ),
                                    )
                                    .on_drag(
                                        ResizeLinkInput,
                                        move |drag, _, window, cx| {
                                            let _ = resize_drag_dialog.update(cx, |this, _| {
                                                if this.resize_drag_origin.is_none() {
                                                    this.resize_drag_origin = Some((
                                                        window.mouse_position().y,
                                                        this.links_input_height,
                                                    ));
                                                }
                                            });
                                            cx.new(|_| drag.clone())
                                        },
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(div().text_xs().text_color(colors.text_muted).child(
                                if sources.is_empty() {
                                    self.t("dialog-add-no-sources")
                                } else {
                                    self.t_count(
                                        "dialog-add-sources-detected",
                                        u64::try_from(sources.len()).unwrap_or(u64::MAX),
                                    )
                                },
                            ))
                            .child(mode_control),
                    )
                    .when_some(probed_meta, |element, meta| {
                        let name_text = meta
                            .resolved_filename
                            .clone()
                            .unwrap_or_else(|| self.t("dialog-add-probe-unknown-name"));
                        let size_text = meta
                            .total_bytes
                            .map(format_bytes)
                            .unwrap_or_else(|| self.t("dialog-add-size-unknown"));
                        element.child(
                            div()
                                .id("add-download-probe-summary")
                                .rounded_md()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.elevated_surface)
                                .px_3()
                                .py_1p5()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .min_w_0()
                                        .child(
                                            Icon::new(IconName::CircleCheck)
                                                .size(IconSize::XSmall)
                                                .color(colors.success),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_xs()
                                                .text_color(colors.text_primary)
                                                .child(name_text),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(colors.text_muted)
                                        .child(size_text),
                                ),
                        )
                    })
                    .when_some(probe_error, |element, err| {
                        element.child(
                            Alert::warning("add-download-probe-error", self.te(&err)).xsmall(),
                        )
                    })
                    .when_some(matched_mirror, |element, mirror| {
                        let rule_name = mirror.matched_rule_name.unwrap_or_default();
                        let redacted_target = ariadeck_domain::redact_source_uri(&mirror.rewritten);
                        let summary = self.t_args(
                            "dialog-add-mirror-summary",
                            &[
                                ("rule", FluentValue::from(rule_name)),
                                ("target", FluentValue::from(redacted_target)),
                            ],
                        );
                        element.child(
                            div()
                                .id("add-download-mirror-banner")
                                .rounded_md()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.elevated_surface)
                                .px_3()
                                .py_1p5()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(colors.text_secondary)
                                        .child(summary),
                                )
                                .child(
                                    div().flex_none().child(
                                        Checkbox::new("toggle-add-mirror-rewrite")
                                            .checked(self.use_mirror_rewrite)
                                            .label(self.t("dialog-add-mirror-enable"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_mirror_rewrite(cx);
                                            })),
                                    ),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors.text_secondary)
                                    .child(self.t("dialog-add-if-file-exists")),
                            )
                            .child(conflict_control),
                    )
                    .when(
                        file_conflict == FileConflictPolicyView::Overwrite,
                        |element| {
                            element.child(animate_fade_settle(
                                div().id("add-download-overwrite-warning-wrap").child(
                                    Alert::warning(
                                        "add-download-overwrite-warning",
                                        self.t("ui-overwrite-warning"),
                                    )
                                    .xsmall(),
                                ),
                                "add-download-overwrite-warning-enter",
                                px(4.0),
                                140,
                                reduced_motion,
                            ))
                        },
                    )
                    .child(self.render_advanced_section(pending, matched_preset_names, colors, cx)),
                "add-download-mode-links-enter",
                px(4.0),
                140,
                reduced_motion,
            ),
            AddDownloadInputModeView::MetadataFiles => animate_fade_settle(
                div()
                    .id("add-download-mode-metadata")
                    .child(self.render_metadata_file_picker(pending, preview_pending, cx)),
                "add-download-mode-metadata-enter",
                px(4.0),
                140,
                reduced_motion,
            ),
        };

        div()
            .flex()
            .flex_col()
            .gap_2()
            .on_drag_move(
                cx.listener(|this, e: &DragMoveEvent<ResizeLinkInput>, _window, cx| {
                    let Some((origin_y, origin_h)) = this.resize_drag_origin else {
                        return;
                    };
                    let delta: f32 = (e.event.position.y - origin_y).into();
                    let new_h =
                        (origin_h + delta).clamp(MIN_LINKS_INPUT_HEIGHT, MAX_LINKS_INPUT_HEIGHT);
                    if (new_h - this.links_input_height).abs() > 0.01 {
                        this.links_input_height = new_h;
                        cx.emit(AddDownloadDialogEvent::LinksInputHeightChanged(new_h));
                        cx.notify();
                    }
                }),
            )
            .child(div().flex().items_start().child(input_mode_control))
            .child(category_picker)
            .child(mode_section)
            .when(!self.results.is_empty(), |element| {
                element.child(animate_fade_settle(
                    div()
                        .id("add-download-results-wrap")
                        .child(self.render_result_list(colors)),
                    "add-download-results-enter",
                    px(4.0),
                    150,
                    reduced_motion,
                ))
            })
            .when_some(error, |element, error| {
                let message = self.te(&error);
                element.child(Alert::error("add-download-error", message).xsmall())
            })
    }
}
