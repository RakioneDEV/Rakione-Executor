// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    pub(super) fn section_general(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.settings;
        ui.columns(3, |cols| {
            tile(&mut cols[0], &mut s.exec_shortcut, Icon::Play, "Ctrl+Enter executes", "Run the current tab from anywhere");
            tile(&mut cols[1], &mut s.autoexec_enabled, Icon::Refresh, "Auto-execute on connect", "Send the flagged library scripts once when the socket first appears");
            tile(&mut cols[2], &mut s.decompiler, Icon::Editor, "Decompiler", "Lets scripts use decompile(). Runs the bundled Tovek decompiler on this computer");
        });
        widgets::panel(ui, "", |ui| {
            opt(ui, &mut s.launch_nightcap, "Launch Nightcap with Rakione", "Starts Nightcap as soon as Rakione opens");
            opt(ui, &mut s.auto_update, "Automatic updates", "Looks for a new version when Rakione starts and installs it. It is used after a restart");
            opt(ui, &mut s.discord_rpc, "Discord RPC", "Shows Rakione Executor on your Discord profile");
        });
        widgets::panel(ui, "Flagged for auto-execute", |ui| {
            let acc = theme::accent(ui);
            let mut remove: Option<usize> = None;
            if s.autoexec.is_empty() {
                ui.label(small("No scripts flagged. Use Auto-exec in the Library preview."));
            }
            for (i, path) in s.autoexec.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (glyph, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    icons::paint(ui.painter(), glyph, Icon::Play, acc.base);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, None, "Remove", Style::Ghost).clicked() {
                            remove = Some(i);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(path).monospace().color(TEXT)).truncate());
                        });
                    });
                });
            }
            if let Some(i) = remove {
                s.autoexec.remove(i);
            }
        });
        widgets::panel(ui, "Script search", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Provider").color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("settings_script_provider")
                        .selected_text(if s.script_provider == "rscripts" { "RScripts.net" } else { "ScriptBlox (Default)" })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.script_provider, "scriptblox".into(), "ScriptBlox (Default)");
                            ui.selectable_value(&mut s.script_provider, "rscripts".into(), "RScripts.net");
                        });
                });
            });
            let is_rscripts = s.script_provider == "rscripts";
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(if is_rscripts { "RScripts API key (required)" } else { "ScriptBlox API key (optional)" }).color(TEXT));
                    ui.label(small(if is_rscripts {
                        "Generate a key at rscripts.net/dashboard/api (rsc_live_...)"
                    } else {
                        "Not needed for public search. Only for executor management endpoints."
                    }));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let key_buf = if is_rscripts { &mut s.rscripts_api_key } else { &mut s.scriptblox_api_key };
                    ui.add(
                        egui::TextEdit::singleline(key_buf)
                            .password(true)
                            .desired_width(220.0)
                            .hint_text(if is_rscripts { "rsc_live_..." } else { "Optional" }),
                    );
                });
            });
        });
    }

    pub(super) fn section_appearance(&mut self, ui: &mut egui::Ui) {
        split(
            ui,
            &mut self.settings,
            |s, ui| {
                widgets::panel(ui, "Accent colour", |ui| {
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.columns(ACCENTS.len(), |cols| {
                            for (i, (name, color)) in ACCENTS.iter().enumerate() {
                                if swatch(&mut cols[i], name, *color, s.accent == i) {
                                    s.accent = i;
                                }
                            }
                        });
                    });
                    ui.label(small("Orange is the Rakione default"));
                });
                widgets::panel(ui, "Size", |ui| {
                    slider(ui, "Interface scale", "Scales the whole window", &mut s.ui_scale, 0.75..=1.75, 0.05, 2);
                    slider(ui, "Interface font size", "", &mut s.ui_font_size, 11.0..=18.0, 0.5, 1);
                    slider(ui, "Editor font size", "Also Ctrl+Wheel and Ctrl+Plus or Minus", &mut s.editor_font_size, 9.0..=32.0, 0.5, 1);
                });
                widgets::panel(ui, "", |ui| opt(ui, &mut s.compact, "Compact density", "Tighter spacing and smaller controls"));
            },
            |s, ui| {
                let height = ui.available_height();
                widgets::panel(ui, "Preview", |ui| {
                    ui.horizontal(|ui| {
                        widgets::button(ui, Some(Icon::Play), "Execute", Style::Primary);
                        widgets::button(ui, Some(Icon::File), "Run file", Style::Normal);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let acc = theme::accent(ui);
                            let (rect, _) = ui.allocate_exact_size(vec2(32.0, 18.0), Sense::hover());
                            widgets::paint_switch(ui.painter(), rect, true, acc);
                        });
                    });
                    editor_preview(ui, s, height - 100.0);
                });
            },
        );
    }

    pub(super) fn section_editor(&mut self, ui: &mut egui::Ui) {
        split(
            ui,
            &mut self.settings,
            |s, ui| {
                widgets::panel(ui, "Indentation", |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Tab size").color(TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| stepper(ui, &mut s.tab_size, 1, 1..=8));
                    });
                    opt(ui, &mut s.use_spaces, "Indent with spaces", "Off inserts tab characters");
                    opt(ui, &mut s.auto_indent, "Auto-indent", "Keep indentation on Enter, indent after blocks");
                });
                widgets::panel(ui, "Typing and display", |ui| {
                    opt(ui, &mut s.auto_close, "Auto-close brackets and quotes", "");
                    opt(ui, &mut s.word_wrap, "Word wrap", "Alt+Z");
                    opt(ui, &mut s.line_numbers, "Line numbers", "");
                    opt(ui, &mut s.highlight_line, "Highlight current line", "");
                    opt(ui, &mut s.editor_console, "Console strip under the editor", "");
                });
            },
            |s, ui| {
                let height = ui.available_height();
                widgets::panel(ui, "Preview", |ui| editor_preview(ui, s, height - 60.0));
            },
        );
    }

    pub(super) fn section_console(&mut self, ui: &mut egui::Ui) {
        let before = (self.settings.timestamps, self.settings.autoscroll);
        split(
            ui,
            &mut self.settings,
            |s, ui| {
                widgets::panel(ui, "Buffer", |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new("Maximum lines").color(TEXT));
                            ui.label(small("Older lines are dropped"));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| stepper(ui, &mut s.max_lines, 500, 100..=100_000));
                    });
                });
                widgets::panel(ui, "When the console opens", |ui| {
                    opt(ui, &mut s.timestamps, "Show timestamps by default", "");
                    opt(ui, &mut s.autoscroll, "Follow newest line by default", "");
                });
            },
            |s, ui| {
                let height = ui.available_height();
                widgets::panel(ui, "Preview", |ui| log_preview(ui, (height - 60.0).max(100.0), s.timestamps, SAMPLE_LOG));
            },
        );
        let s = &self.settings;
        if before != (s.timestamps, s.autoscroll) {
            self.console.timestamps = s.timestamps;
            self.console.autoscroll = s.autoscroll;
        }
    }

    pub(super) fn section_paths(&mut self, ui: &mut egui::Ui) {
        let mut open_scripts = false;
        let mut pick = false;
        let s = &mut self.settings;
        let (scripts, sock, log) = (s.scripts_path(), s.sock(), s.log());
        let warning = if scripts.exists() { "" } else { "The scripts folder does not exist yet; it is created when you add a script." };
        path_panel(
            ui,
            "Scripts folder",
            "Empty uses the config folder",
            &mut s.scripts_dir,
            &scripts.display().to_string(),
            |ui| {
                if widgets::normal(ui, "Open").clicked() {
                    open_scripts = true;
                }
                if widgets::button(ui, Some(Icon::Folder), "Browse", Style::Normal).clicked() {
                    pick = true;
                }
            },
            warning,
        );
        path_panel(ui, "Socket", "Empty uses RAKIONE_SOCK or a private folder of your user", &mut s.sock_path, &sock, |_| {}, "");
        path_panel(ui, "Log file", "Empty uses RAKIONE_LOG or the built-in default", &mut s.log_path, &log, |_| {}, "");
        if pick {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                self.settings.scripts_dir = dir.to_string_lossy().into_owned();
            }
        }
        if open_scripts {
            let dir = self.settings.scripts_path();
            let _ = std::fs::create_dir_all(&dir);
            self.open_folder(&dir);
        }
    }

    fn mcp_server_path(&self) -> String {
        let custom = self.settings.mcp.server_path.trim();
        if !custom.is_empty() {
            return custom.to_string();
        }
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("rakione-mcp")))
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "rakione-mcp".into())
    }

    fn refresh_mcp_clients(&mut self) {
        let env = rakione::core::mcp::clients::ClientEnv::from_process();
        self.set_ui.mcp_clients = rakione::core::mcp::clients::detect_all(&env);
        self.set_ui.mcp_scanned = true;
    }

    pub(super) fn section_mcp(&mut self, ui: &mut egui::Ui) {
        let enabled_before = self.settings.mcp.enabled;
        let server = self.mcp_server_path();
        let mut copy = false;
        let mut rescan = false;
        let mut ask_connect: Option<&'static str> = None;
        let mut cancel_connect = false;
        let mut action: Option<(&'static str, bool)> = None;
        let mut dismiss_reboot = false;

        {
            let s = &mut self.settings;
            widgets::panel(ui, "MCP server", |ui| {
                opt(ui, &mut s.mcp.enabled, "Enable MCP server", "Off by default. When off, rakione-mcp exposes no tools and refuses calls");
                opt(ui, &mut s.mcp.read_only, "Read-only mode", "Blocks running scripts and every write or delete tool");
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Server binary").color(TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, Some(Icon::Copy), "Copy path", Style::Normal).clicked() {
                            copy = true;
                        }
                    });
                });
                ui.visuals_mut().extreme_bg_color = RAISED;
                ui.add(
                    egui::TextEdit::singleline(&mut s.mcp.server_path)
                        .hint_text("default: rakione-mcp beside this program")
                        .font(egui::TextStyle::Monospace)
                        .desired_width(ui.available_width())
                        .margin(egui::Margin::symmetric(10, 6)),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(small("In use:"));
                    ui.label(RichText::new(&server).monospace().size(11.0).color(DIM));
                    if !std::path::Path::new(&server).is_file() {
                        ui.label(RichText::new("(not found)").small().color(WARN));
                    }
                });
                ui.label(small(
                    "Any MCP client can call this binary as a stdio server. It uses the socket, log and scripts paths from the Paths section.",
                ));
            });

            widgets::panel(ui, "Tool groups", |ui| {
                if s.mcp.read_only {
                    ui.label(RichText::new("Read-only mode is on: execute and write tools are hidden.").small().color(WARN));
                }
                ui.columns(2, |cols| {
                    opt(&mut cols[0], &mut s.mcp.tools_execute, "Execute", "execute_script, execute_file");
                    opt(&mut cols[0], &mut s.mcp.tools_scripts, "Script library", "list, read, write, delete, search scripts");
                    opt(&mut cols[0], &mut s.mcp.tools_logs, "Logs", "read_log, list_logs");
                    opt(&mut cols[1], &mut s.mcp.tools_workspace, "Workspace files", "list, read, write and delete in the executor workspace");
                    opt(&mut cols[1], &mut s.mcp.tools_info, "Status and API", "connection_status, get_info, list_luau_functions");
                });
            });
        }

        let enabled_now = self.settings.mcp.enabled;
        if enabled_now && (!enabled_before || !self.set_ui.mcp_scanned) {
            self.refresh_mcp_clients();
        }
        if !enabled_now {
            self.set_ui.mcp_confirm_connect = None;
            self.set_ui.mcp_reboot_prompt = None;
        }

        widgets::panel(ui, "AI clients", |ui| {
            if !enabled_now {
                ui.label(small("Enable the MCP server above to scan for installed AI clients."));
                return;
            }
            if let Some(reboot_id) = self.set_ui.mcp_reboot_prompt {
                let name = rakione::core::mcp::clients::spec(reboot_id).map(|s| s.name).unwrap_or(reboot_id);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Added Rakione MCP to {name}. Restart {name} so it loads the new server."
                        ))
                        .small()
                        .color(WARN),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, None, "Dismiss", Style::Ghost).clicked() {
                            dismiss_reboot = true;
                        }
                    });
                });
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                ui.label(small("Click an installed client to confirm adding Rakione's MCP config."));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, Some(Icon::Refresh), "Rescan", Style::Ghost).clicked() {
                        rescan = true;
                    }
                });
            });
            let clients = self.set_ui.mcp_clients.clone();
            let pending = self.set_ui.mcp_confirm_connect;
            for c in &clients {
                let detail = if c.installed {
                    format!(
                        "{}  ·  {}",
                        if c.command_found { "detected on PATH" } else { "detected by configuration" },
                        c.config_path.display()
                    )
                } else {
                    format!("not detected  ·  {}", c.config_path.display())
                };
                action_row(ui, Icon::Mcp, c.name, &detail, false, |ui| {
                    if c.registered {
                        if widgets::button(ui, None, "Disconnect", Style::Danger).clicked() {
                            action = Some((c.id, false));
                        }
                    } else if pending == Some(c.id) {
                        if widgets::button(ui, None, "Cancel", Style::Ghost).clicked() {
                            cancel_connect = true;
                        }
                        if widgets::button(ui, None, "Add config", Style::Primary).clicked() {
                            action = Some((c.id, true));
                        }
                    } else {
                        ui.add_enabled_ui(c.installed, |ui| {
                            if widgets::normal(ui, "Connect").clicked() {
                                ask_connect = Some(c.id);
                            }
                        });
                    }
                });
                if pending == Some(c.id) {
                    ui.label(
                        RichText::new(format!(
                            "Add Rakione MCP entry to {}?",
                            c.config_path.display()
                        ))
                        .small()
                        .color(DIM),
                    );
                }
            }
        });

        let s = &self.settings;
        widgets::panel(ui, "Paths used by the server", |ui| {
            widgets::kv(ui, "Socket", &s.sock());
            widgets::kv(ui, "Log file", &s.log());
            widgets::kv(ui, "Scripts folder", &s.scripts_path().display().to_string());
            widgets::kv(ui, "Workspace", &rakione::core::workspace::root().display().to_string());
        });

        if copy {
            ui.ctx().copy_text(server.clone());
            self.notify(Kind::Ok, "Copied the MCP server path");
        }
        if rescan {
            self.refresh_mcp_clients();
        }
        if let Some(id) = ask_connect {
            self.set_ui.mcp_confirm_connect = Some(id);
        }
        if cancel_connect {
            self.set_ui.mcp_confirm_connect = None;
        }
        if dismiss_reboot {
            self.set_ui.mcp_reboot_prompt = None;
        }
        if let Some((id, connect)) = action {
            self.set_ui.mcp_confirm_connect = None;
            let env = rakione::core::mcp::clients::ClientEnv::from_process();
            let outcome = if connect {
                rakione::core::mcp::clients::register(id, &env, &server)
                    .map(|p| format!("Connected {} ({}) — restart {} to load it", id, p.display(), id))
            } else {
                rakione::core::mcp::clients::unregister(id, &env)
                    .map(|changed| if changed { format!("Disconnected {id}") } else { format!("{id} was not connected") })
            };
            match outcome {
                Ok(msg) => {
                    if connect {
                        self.set_ui.mcp_reboot_prompt = Some(id);
                    }
                    self.notify(Kind::Ok, msg);
                }
                Err(e) => self.notify(Kind::Err, e),
            }
            self.refresh_mcp_clients();
        }
    }

    pub(super) fn section_advanced(&mut self, ui: &mut egui::Ui) {
        let config = crate::config::config_dir();
        action_row(ui, Icon::Folder, "Config folder", &config.display().to_string(), false, |ui| {
            if widgets::normal(ui, "Open").clicked() {
                let _ = std::fs::create_dir_all(&config);
                self.open_folder(&config);
            }
        });
        action_row(ui, Icon::History, "Recent runs", "The run list on Home, this session only", false, |ui| {
            ui.add_enabled_ui(!self.history.is_empty(), |ui| {
                if widgets::button(ui, Some(Icon::Trash), "Clear", Style::Normal).clicked() {
                    self.history.clear();
                }
            });
        });
        action_row(ui, Icon::Info, "Luarmor workaround", "Until Luarmor supports Rakione. Turn off for its compatibility test", false, |ui| {
            widgets::toggle(ui, &mut self.settings.luarmor_workaround, "");
        });
        let ask = egui::Id::new("raknet_warning");
        let mut raknet = self.settings.raknet;
        action_row(ui, Icon::Info, "RakNet functions", "Lets scripts read and send game packets. Ban risk. Restart Roblox after changing", false, |ui| {
            if widgets::toggle(ui, &mut raknet, "").changed() {
                ui.data_mut(|d| d.insert_temp(ask, raknet));
                if !raknet {
                    self.settings.raknet = false;
                }
            }
        });
        if ui.data(|d| d.get_temp::<bool>(ask)) == Some(true) {
            ui.label(small("Using RakNet functions makes Roblox use its older network transport and can get your account banned. Rakione and its developers are not responsible if Roblox bans you."));
            ui.horizontal(|ui| {
                if widgets::normal(ui, "I understand, enable").clicked() {
                    self.settings.raknet = true;
                    ui.data_mut(|d| d.insert_temp(ask, false));
                }
                if widgets::normal(ui, "Cancel").clicked() {
                    ui.data_mut(|d| d.insert_temp(ask, false));
                }
            });
        }
        action_row(ui, Icon::Info, "Spoofer", "Fake the values picked below", false, |ui| {
            widgets::toggle(ui, &mut self.settings.spoofer, "");
        });
        if self.settings.spoofer {
            let s = &mut self.settings;
            for (title, desc, on) in [
                ("Spoof HWID", "gethwid() and the fingerprint header", &mut s.spoof_hwid),
                ("Spoof IP", "IP headers and the Spoofer proxy", &mut s.spoof_ip),
                ("Spoof UserId", "LocalPlayer.UserId as scripts read it. New scripts only", &mut s.spoof_userid),
                ("Spoof game id", "Roblox-Game-Id and Roblox-Session-Id headers", &mut s.spoof_gameid),
            ] {
                action_row(ui, Icon::Info, title, desc, false, |ui| {
                    widgets::toggle(ui, on, "");
                });
            }
        }
        let proxy = &mut self.settings.spoofer_proxy;
        let valid = !crate::config::proxy_url(proxy).is_empty();
        let in_use = if self.settings.spoofer && self.settings.spoof_ip && valid { crate::config::proxy_url(proxy) } else { "none: direct connection".to_owned() };
        let warning = if proxy.trim().is_empty() || valid { "" } else { "Not used: it must start with http:// or socks5://, such as socks5://127.0.0.1:1080" };
        path_panel_hint(
            ui,
            "Spoofer proxy",
            "For HttpGet, HttpPost and request",
            proxy,
            &in_use,
            "http://host:port or socks5://host:port",
            |_| {},
            warning,
        );
        action_row(ui, Icon::Refresh, "Rotate spoof", "New values, applied immediately", false, |ui| {
            if widgets::normal(ui, "Rotate spoof").clicked() {
                rakione::functions::http::spoof::rotate();
                self.notify(Kind::Ok, "Rotated. New values apply immediately.");
            }
        });
        widgets::panel(ui, "", |ui| {
            let line = |ui: &mut egui::Ui, name: &str, value: &str| {
                ui.horizontal(|ui| {
                    ui.label(small(name));
                    ui.label(RichText::new(value).monospace().size(11.0).color(DIM));
                });
            };
            let short = |s: &str| format!("{}\u{2026}", s.chars().take(12).collect::<String>());
            match rakione::functions::http::spoof::peek() {
                Some(id) => {
                    line(ui, "Spoofed fingerprint:", &short(&id.fingerprint));
                    line(ui, "IP:", &id.ip);
                    line(ui, "UserId:", &id.user_id.to_string());
                    line(ui, "Game id:", &id.game_id);
                }
                None => {
                    ui.label(small("Nothing saved yet: made the first time they are needed"));
                }
            }
            line(ui, "Real fingerprint:", &short(&rakione::functions::http::spoof::real_fingerprint()));
            ui.label(small("gethwid() returns the spoofed one with Spoofer and Spoof HWID on, the real one otherwise."));
        });
        ui.add_space(6.0);
        action_row(ui, Icon::Refresh, "Reset settings", "Restores every setting to its default", true, |ui| {
            if self.set_ui.confirm_reset {
                if widgets::normal(ui, "Cancel").clicked() {
                    self.set_ui.confirm_reset = false;
                }
                if widgets::button(ui, None, "Confirm reset", Style::Danger).clicked() {
                    self.settings = Settings::default();
                    self.console.timestamps = self.settings.timestamps;
                    self.console.autoscroll = self.settings.autoscroll;
                    self.set_ui.confirm_reset = false;
                    self.notify(Kind::Ok, "Settings reset to defaults");
                }
            } else if widgets::normal(ui, "Reset to defaults").clicked() {
                self.set_ui.confirm_reset = true;
            }
        });
    }

    pub(super) fn section_about(&mut self, ui: &mut egui::Ui) {
        let commit = option_env!("GITHUB_SHA").map_or("local build", |s| s);
        let short: String = commit.chars().take(10).collect();

        let (hero, _) = ui.allocate_exact_size(vec2(ui.available_width(), 270.0), Sense::hover());
        let p = ui.painter().with_clip_rect(hero.intersect(ui.clip_rect()));
        crate::loading::backdrop(&p, hero);
        p.rect_stroke(hero, theme::radius(12), Stroke::new(8.0, theme::BG), StrokeKind::Outside);
        let logo = Rect::from_center_size(pos2(hero.center().x, hero.top() + 105.0), vec2(150.0, 150.0));
        crate::logo::image(ui.ctx(), 150.0).paint_at(ui, logo);
        p.text(pos2(hero.center().x, hero.top() + 208.0), egui::Align2::CENTER_CENTER, "Rakione", theme::head(26.0), TEXT);
        p.text(
            pos2(hero.center().x, hero.top() + 236.0),
            egui::Align2::CENTER_CENTER,
            format!("Version {}  ·  Build {short}", env!("CARGO_PKG_VERSION")),
            FontId::proportional(13.0),
            DIM,
        );

        widgets::panel(ui, "", |ui| {
            widgets::kv(ui, "Socket", &self.settings.sock());
            widgets::kv(ui, "Log file", &self.settings.log());
            widgets::kv(ui, "Scripts folder", &self.settings.scripts_path().display().to_string());
            widgets::kv(ui, "Config folder", &crate::config::config_dir().display().to_string());
        });

        widgets::panel(ui, "Licenses", |ui| {
            ui.label(small(
                "Rakione runs Roblox in its own modified fork of Nightcap. Nightcap is by komaruworld, CoderDayton and the \
                 Nightcap contributors, under the Apache License 2.0. The fork is not made or supported by them.",
            ));
            ui.label(small(
                "Videos in games use FFmpeg under the LGPLv2.1. decompile uses Tovek, under the MIT license. The licenses \
                 folder has the full texts and lists everything else.",
            ));
            let folder = std::env::current_exe().ok().map(|exe| exe.with_file_name("licenses")).filter(|dir| dir.is_dir());
            if let Some(folder) = folder
                && widgets::button(ui, Some(Icon::Folder), "Open licenses", widgets::Style::Normal).clicked()
            {
                self.open_folder(&folder);
            }
        });
    }
}

pub(super) fn section_keybindings(ui: &mut egui::Ui) {
    let of = |a: Action| (a.shortcut(), a.label());
    let editing = |keys: &str| EDITING_SHORTCUTS.iter().find(|(k, _)| *k == keys).map_or(("", ""), |(k, d)| (*k, *d));
    let groups = [
        (
            "Run and tabs",
            vec![
                of(Action::Execute),
                of(Action::ExecuteSelection),
                of(Action::ExecuteFile),
                of(Action::NewTab),
                of(Action::CloseTab),
                of(Action::ReopenTab),
                of(Action::NextTab),
                of(Action::PrevTab),
                editing("Middle-click tab"),
                editing("Double-click tab"),
                of(Action::Save),
                of(Action::SaveAs),
                of(Action::OpenFile),
            ],
        ),
        (
            "Editing",
            vec![
                of(Action::Find),
                of(Action::Replace),
                of(Action::FindNext),
                of(Action::FindPrev),
                of(Action::GotoLine),
                of(Action::ToggleComment),
                of(Action::DuplicateLine),
                of(Action::Complete),
                editing("Tab / Shift+Tab"),
                editing("Enter"),
                of(Action::ToggleWrap),
            ],
        ),
        (
            "View and navigation",
            vec![
                ("Ctrl+1 to 4", "Home, Editor, Library, Console"),
                of(Action::GoSettings),
                editing("Ctrl+P"),
                editing("Ctrl+Shift+P"),
                of(Action::ZoomIn),
                of(Action::ZoomOut),
                of(Action::ZoomReset),
                editing("Ctrl+Wheel"),
                of(Action::Help),
                editing("Esc"),
            ],
        ),
    ];
    ui.columns(3, |cols| {
        for (col, (title, rows)) in cols.iter_mut().zip(groups) {
            widgets::panel(col, title, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (keys, what) in rows {
                    key_row(ui, keys, what);
                }
            });
        }
    });
}
