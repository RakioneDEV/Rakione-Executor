// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    pub(in crate::modern) fn library_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.library_toolbar(ui);
        ui.add_space(6.0);
        let is_discover = self.lib.filter.view == View::Discover;
        if is_discover && !self.lib.discover.initialized {
            self.lib.discover.fetch(&self.settings, self.lib.filter.search.clone());
        }
        if !is_discover && self.lib.truncated() {
            ui.label(egui::RichText::new("The library is large: only the first 5000 scripts are listed.").small().color(theme::WARN));
        }
        let card = egui::Frame::new()
            .fill(theme::PANEL)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(10));
        if !is_discover {
            egui::Panel::right("lib_preview")
                .resizable(true)
                .default_size(370.0)
                .size_range(240.0..=640.0)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: 10, ..Default::default() }))
                .show(ui, |ui| {
                    card.inner_margin(egui::Margin::symmetric(16, 14)).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        self.preview_pane(ui);
                    });
                });
        }
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            card.inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if is_discover {
                    self.discover_list(ui);
                } else {
                    self.script_list(ui, &ctx);
                }
            });
        });
        if is_discover {
            self.discover_popup(&ctx);
        }
    }

    fn library_actions(&mut self, ui: &mut egui::Ui, reversed: bool) {
        let mut order = [0, 1, 2, 3, 4];
        if reversed {
            order.reverse();
        }
        for which in order {
            let pre = if self.lib.cur_dir.is_empty() { String::new() } else { format!("{}/", self.lib.cur_dir) };
            match which {
                0 => {
                    if widgets::button(ui, Some(Icon::Plus), "Script", Style::Primary).clicked() {
                        self.lib.prompt = Some(Prompt::NewScript(pre));
                        self.lib.prompt_focus = true;
                    }
                }
                1 => {
                    if widgets::button(ui, Some(Icon::Folder), "Folder", Style::Normal).clicked() {
                        self.lib.prompt = Some(Prompt::NewFolder(pre));
                        self.lib.prompt_focus = true;
                    }
                }
                2 => {
                    if widgets::button(ui, Some(Icon::Import), "Import", Style::Normal).on_hover_text("Copy script files into the library. You can also drop files on the window.").clicked() {
                        self.import_dialog();
                    }
                }
                3 => {
                    if icons::button(ui, Icon::Refresh, "Reload from disk").clicked() {
                        self.lib.mark_dirty();
                    }
                }
                _ => {
                    if icons::button(ui, Icon::Folder, "Open the scripts folder in the file manager").clicked() {
                        let d = self.lib.root().to_path_buf();
                        let _ = std::fs::create_dir_all(&d);
                        self.open_folder(&d);
                    }
                }
            }
        }
    }

    fn library_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            widgets::segmented(
                ui,
                &mut self.lib.filter.view,
                &[(View::All, "All"), (View::Favourites, "Favourites"), (View::Recent, "Recent"), (View::Discover, "Discover")],
            );
            let is_discover = self.lib.filter.view == View::Discover;
            let search_resp = widgets::search_field(
                ui,
                &mut self.lib.filter.search,
                if is_discover { "Search scripts" } else { "Search scripts and tags" },
                220.0,
            );
            if is_discover {
                let mut refetch = search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                egui::ComboBox::from_id_salt("lib_disc_sort")
                    .selected_text(match self.lib.discover.sort {
                        discover::DiscoverSort::Trending => "Sort: Trending",
                        discover::DiscoverSort::UpdatedAt => "Sort: Updated",
                        discover::DiscoverSort::Views => "Sort: Views",
                        discover::DiscoverSort::Likes => "Sort: Likes",
                        discover::DiscoverSort::Dislikes => "Sort: Dislikes",
                        discover::DiscoverSort::CreatedAt => "Sort: Newest",
                        discover::DiscoverSort::Accuracy => "Sort: Accuracy",
                    })
                    .show_ui(ui, |ui| {
                        use discover::DiscoverSort;
                        refetch |= ui.selectable_value(&mut self.lib.discover.sort, DiscoverSort::Trending, "Trending").clicked();
                        refetch |= ui.selectable_value(&mut self.lib.discover.sort, DiscoverSort::UpdatedAt, "Updated").clicked();
                        refetch |= ui.selectable_value(&mut self.lib.discover.sort, DiscoverSort::Views, "Views").clicked();
                        refetch |= ui.selectable_value(&mut self.lib.discover.sort, DiscoverSort::Likes, "Most liked").clicked();
                        refetch |= ui.selectable_value(&mut self.lib.discover.sort, DiscoverSort::Dislikes, "Most disliked").clicked();
                        refetch |= ui.selectable_value(&mut self.lib.discover.sort, DiscoverSort::CreatedAt, "Newest").clicked();
                        refetch |= ui.selectable_value(&mut self.lib.discover.sort, DiscoverSort::Accuracy, "Accuracy (search)").clicked();
                        ui.separator();
                        refetch |= ui.selectable_value(&mut self.lib.discover.filters.order, discover::SortOrder::Desc, "Order: Descending").clicked();
                        refetch |= ui.selectable_value(&mut self.lib.discover.filters.order, discover::SortOrder::Asc, "Order: Ascending").clicked();
                    });
                let count = self.lib.discover.filters.active_count();
                let filter_label = if count > 0 { format!("Filters ({count})") } else { "Filters".to_string() };
                let filter_btn = widgets::button(
                    ui,
                    None,
                    &filter_label,
                    if self.lib.discover.filters_open || count > 0 { Style::Primary } else { Style::Normal },
                );
                if filter_btn.clicked() {
                    self.lib.discover.filters_open = !self.lib.discover.filters_open;
                }
                if self.lib.discover.filters_open {
                    use discover::{DiscoverMode, TriState};
                    let ctx = ui.ctx().clone();
                    let pos = egui::pos2(filter_btn.rect.left(), filter_btn.rect.bottom() + 6.0);
                    let mut close_filters = ctx.input(|i| i.key_pressed(egui::Key::Escape));
                    let area_resp = egui::Area::new(egui::Id::unique("lib_disc_filters_popover"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(pos)
                        .show(&ctx, |ui| {
                            egui::Frame::new()
                                .fill(theme::PANEL)
                                .stroke(egui::Stroke::new(1.0, BORDER))
                                .corner_radius(theme::radius(10))
                                .inner_margin(egui::Margin::same(14))
                                .show(ui, |ui| {
                                    ui.set_width(270.0);
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("Filters").font(theme::head(14.0)).color(TEXT));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if icons::button(ui, Icon::Close, "Close").clicked() {
                                                close_filters = true;
                                            }
                                        });
                                    });
                                    ui.add_space(8.0);
                                    let f = &mut self.lib.discover.filters;
                                    egui::Grid::new("lib_disc_filter_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                                        ui.label(egui::RichText::new("Mode").color(DIM));
                                        egui::ComboBox::from_id_salt("lib_disc_mode")
                                            .width(150.0)
                                            .selected_text(match f.mode {
                                                DiscoverMode::All => "Any",
                                                DiscoverMode::Free => "Free",
                                                DiscoverMode::Paid => "Paid",
                                            })
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut f.mode, DiscoverMode::All, "Any");
                                                ui.selectable_value(&mut f.mode, DiscoverMode::Free, "Free");
                                                ui.selectable_value(&mut f.mode, DiscoverMode::Paid, "Paid");
                                            });
                                        ui.end_row();

                                        ui.label(egui::RichText::new("Verified").color(DIM));
                                        egui::ComboBox::from_id_salt("lib_disc_verified")
                                            .width(150.0)
                                            .selected_text(match f.verified {
                                                TriState::Any => "Any",
                                                TriState::Yes => "Verified",
                                                TriState::No => "Unverified",
                                            })
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut f.verified, TriState::Any, "Any");
                                                ui.selectable_value(&mut f.verified, TriState::Yes, "Verified");
                                                ui.selectable_value(&mut f.verified, TriState::No, "Unverified");
                                            });
                                        ui.end_row();

                                        ui.label(egui::RichText::new("Key system").color(DIM));
                                        egui::ComboBox::from_id_salt("lib_disc_key")
                                            .width(150.0)
                                            .selected_text(match f.key {
                                                TriState::Any => "Any",
                                                TriState::Yes => "Key System",
                                                TriState::No => "Keyless",
                                            })
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut f.key, TriState::Any, "Any");
                                                ui.selectable_value(&mut f.key, TriState::No, "Keyless");
                                                ui.selectable_value(&mut f.key, TriState::Yes, "Key System");
                                            });
                                        ui.end_row();

                                        ui.label(egui::RichText::new("Universal").color(DIM));
                                        egui::ComboBox::from_id_salt("lib_disc_univ")
                                            .width(150.0)
                                            .selected_text(match f.universal {
                                                TriState::Any => "Any",
                                                TriState::Yes => "Universal",
                                                TriState::No => "Game only",
                                            })
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut f.universal, TriState::Any, "Any");
                                                ui.selectable_value(&mut f.universal, TriState::Yes, "Universal");
                                                ui.selectable_value(&mut f.universal, TriState::No, "Game only");
                                            });
                                        ui.end_row();

                                        ui.label(egui::RichText::new("Patched").color(DIM));
                                        egui::ComboBox::from_id_salt("lib_disc_patched")
                                            .width(150.0)
                                            .selected_text(match f.patched {
                                                TriState::Yes => "Patched",
                                                _ => "Any",
                                            })
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut f.patched, TriState::Any, "Any");
                                                ui.selectable_value(&mut f.patched, TriState::Yes, "Patched");
                                            });
                                        ui.end_row();

                                        ui.label(egui::RichText::new("Owner").color(DIM));
                                        let r = ui.add(
                                            egui::TextEdit::singleline(&mut f.owner)
                                                .hint_text("username")
                                                .desired_width(150.0)
                                                .margin(egui::Margin::symmetric(8, 5)),
                                        );
                                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                            refetch = true;
                                            close_filters = true;
                                        }
                                        ui.end_row();

                                        ui.label(egui::RichText::new("Place ID").color(DIM));
                                        let r = ui.add(
                                            egui::TextEdit::singleline(&mut f.place_id)
                                                .hint_text("e.g. 2753915549")
                                                .desired_width(150.0)
                                                .margin(egui::Margin::symmetric(8, 5)),
                                        );
                                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                            refetch = true;
                                            close_filters = true;
                                        }
                                        ui.end_row();
                                    });
                                    ui.add_space(6.0);
                                    ui.checkbox(&mut self.lib.discover.filters.strict, egui::RichText::new("Strict search").color(TEXT));
                                    ui.add_space(10.0);
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if widgets::primary(ui, "Apply").clicked() {
                                            refetch = true;
                                            close_filters = true;
                                        }
                                        if widgets::button(ui, None, "Reset", Style::Ghost).clicked() {
                                            self.lib.discover.filters = discover::DiscoverFilters::default();
                                            refetch = true;
                                        }
                                    });
                                });
                        });
                    if close_filters {
                        self.lib.discover.filters_open = false;
                    }
                    let _ = area_resp;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::button(ui, Icon::Refresh, "Refresh").clicked() {
                        refetch = true;
                    }
                    let is_rscripts = self.settings.script_provider == "rscripts";
                    let (name, url) = if is_rscripts {
                        ("Rscripts.net", "https://rscripts.net")
                    } else {
                        ("ScriptBlox.com", "https://scriptblox.com")
                    };
                    ui.hyperlink_to(egui::RichText::new(name).small().color(theme::accent(ui).hover), url);
                    ui.label(egui::RichText::new("Powered by").small().color(DIM));
                });
                if refetch {
                    self.lib.discover.fetch(&self.settings, self.lib.filter.search.clone());
                }
                return;
            }
            egui::ComboBox::from_id_salt("lib_sort")
                .selected_text(match self.lib.filter.sort {
                    Sort::Name => "Sort: Name",
                    Sort::Modified => "Sort: Modified",
                    Sort::Size => "Sort: Size",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.lib.filter.sort, Sort::Name, "Name");
                    ui.selectable_value(&mut self.lib.filter.sort, Sort::Modified, "Modified (newest first)");
                    ui.selectable_value(&mut self.lib.filter.sort, Sort::Size, "Size (largest first)");
                });
            if widgets::chip(ui, "Reverse", self.lib.filter.desc).clicked() {
                self.lib.filter.desc = !self.lib.filter.desc;
            }
            if ui.available_width() > 360.0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.library_actions(ui, true));
            } else {
                self.library_actions(ui, false);
            }
        });
        let all_tags = self.lib.tags.all();
        if !all_tags.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for t in all_tags.iter().take(16) {
                    let on = self.lib.filter.tag.as_deref() == Some(t.as_str());
                    if widgets::chip(ui, t, on).clicked() {
                        self.lib.filter.tag = if on { None } else { Some(t.clone()) };
                    }
                }
            });
        }
        if self.lib.selected.len() > 1 {
            let sel = self.lib.selected.clone();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("{} selected", sel.len())).color(theme::accent(ui).hover));
                if widgets::button(ui, Some(Icon::Play), "Execute", Style::Primary).clicked() {
                    self.lib_run(&sel);
                }
                if widgets::normal(ui, "Favourite").clicked() {
                    self.lib_toggle_fav(&sel);
                }
                if widgets::normal(ui, "Auto-exec").clicked() {
                    self.lib_toggle_autoexec(&sel);
                }
                if widgets::normal(ui, "Tags").clicked() {
                    self.lib.prompt = Some(Prompt::Tags(sel.clone(), String::new()));
                    self.lib.prompt_focus = true;
                }
                if widgets::normal(ui, "Move").clicked() {
                    self.lib.prompt = Some(Prompt::Move(sel.clone(), self.lib.cur_dir.clone()));
                    self.lib.prompt_focus = true;
                }
                if widgets::button(ui, Some(Icon::Trash), "Delete", Style::Danger).clicked() {
                    self.lib.prompt = Some(Prompt::Delete(sel.clone()));
                }
                if widgets::button(ui, None, "Clear", Style::Ghost).clicked() {
                    self.lib.selected.clear();
                }
            });
        }
    }
}
