//! Top-level application state, artwork caching, library syncing, playtime tracking, and frame loop.
use crate::artwork;
use crate::config::{LauncherSettings, Looks};
use crate::kit::ArtAsset;
use crate::launcher::{self, LaunchMode, LogLine, RunningSession};
use crate::library::{self, GameEntry};
use crate::pages;
use crate::saves;
use crate::screenshots;
use crate::shell;
use crate::theme;
use crate::tools::Tools;
use crate::{Args, demo};
use eframe::egui::{self, Key, Modifiers, Rect, Ui, UiBuilder, pos2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Home,
    Library,
    Game,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Warning,
    Error,
}

pub struct Toast {
    pub level: ToastLevel,
    pub text: String,
    pub until: f64,
}

pub struct App {
    pub settings: LauncherSettings,
    pub looks: Looks,
    saved_looks: Looks,
    pub tools: Tools,
    pub games: Vec<GameEntry>,
    pub selected: Option<usize>,
    pub place: Place,
    pub return_place: Place,
    pub game_tab: pages::game::GameTab,
    pub library_filter: pages::library::Filter,
    pub settings_page: pages::settings::Page,
    pub search_query: String,
    pub snapshot_label: String,
    pub running: Option<RunningSession>,
    pub last_log: Vec<LogLine>,
    pub show_log: bool,
    pub lightbox: Option<PathBuf>,
    pub configure_open: bool,
    pub configure_tab: pages::configure::ConfigTab,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_cursor: usize,
    pub palette_just_opened: bool,
    pub toasts: Vec<Toast>,
    pub demo_mode: bool,
    cover_cache: HashMap<String, Option<ArtAsset>>,
    hero_cache: HashMap<String, Option<ArtAsset>>,
    pub shot_textures: HashMap<PathBuf, Option<egui::TextureHandle>>,
    now: f64,
    shot: Option<PathBuf>,
    shot_after: f64,
    shot_sent: bool,
    applied: Option<theme::Tokens>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let mut settings = if args.demo {
            LauncherSettings::default()
        } else {
            LauncherSettings::load()
        };
        let tools = Tools::detect(&settings.tool_paths);
        if !args.demo
            && !crate::config::config_dir().join("settings.json").is_file()
            && let Some((w, h)) = tools.display_res
        {
            settings.defaults.output_width = w;
            settings.defaults.output_height = h;
        }

        let games = if args.demo {
            demo::fill(&mut settings)
        } else {
            library::scan_library(&settings)
        };

        let mut looks = if args.demo { Looks::default() } else { Looks::load() };
        let saved_looks = looks.clone();
        if let Some(theme_id) = args.theme {
            looks.theme = theme_id;
            looks.follow_mr_ripper = false;
        }
        if args.accent.is_some() {
            looks.accent = args.accent;
            looks.follow_mr_ripper = false;
        }

        let selected = if let Some(ref want) = args.game {
            let low = want.to_ascii_lowercase();
            games
                .iter()
                .position(|g| g.slug().eq_ignore_ascii_case(&low) || g.title().to_ascii_lowercase().contains(&low))
                .or_else(|| (!games.is_empty()).then_some(0))
        } else if !games.is_empty() {
            Some(0)
        } else {
            None
        };

        let place = match args.view.as_deref() {
            Some("home") => Place::Home,
            Some("library") => Place::Library,
            Some("settings") => Place::Settings,
            Some("game") => Place::Game,
            _ => {
                if games.is_empty() {
                    Place::Library
                } else {
                    Place::Home
                }
            }
        };

        let game_tab = match args.tab.as_deref() {
            Some("saves") => pages::game::GameTab::Saves,
            Some("files") => pages::game::GameTab::Files,
            _ => pages::game::GameTab::Overview,
        };

        Self {
            settings,
            looks,
            saved_looks,
            tools,
            games,
            selected,
            place,
            return_place: Place::Home,
            game_tab,
            library_filter: pages::library::Filter::default(),
            settings_page: pages::settings::Page::default(),
            search_query: String::new(),
            snapshot_label: String::new(),
            running: None,
            last_log: Vec::new(),
            show_log: false,
            lightbox: None,
            configure_open: args.configure && place == Place::Game && selected.is_some(),
            configure_tab: pages::configure::ConfigTab::Display,
            palette_open: args.palette,
            palette_query: String::new(),
            palette_cursor: 0,
            palette_just_opened: args.palette,
            toasts: Vec::new(),
            demo_mode: args.demo,
            cover_cache: HashMap::new(),
            hero_cache: HashMap::new(),
            shot_textures: HashMap::new(),
            now: 0.0,
            shot: args.shot,
            shot_after: args.shot_after,
            shot_sent: false,
            applied: None,
        }
    }

    pub fn select_game(&mut self, idx: usize) {
        if idx < self.games.len() {
            if self.place != Place::Game {
                self.return_place = match self.place {
                    Place::Library => Place::Library,
                    _ => Place::Home,
                };
            }
            self.selected = Some(idx);
            self.place = Place::Game;
            self.configure_open = false;
        }
    }

    pub fn open_configure(&mut self, idx: usize, tab: pages::configure::ConfigTab) {
        if idx < self.games.len() {
            self.select_game(idx);
            self.configure_tab = tab;
            self.configure_open = true;
        }
    }

    pub fn open_favorites(&mut self) {
        self.library_filter = pages::library::Filter::Favorites;
        self.place = Place::Library;
        self.configure_open = false;
    }

    pub fn go_back(&mut self) {
        if self.place == Place::Game {
            self.place = self.return_place;
            self.configure_open = false;
        }
    }

    pub fn toggle_favorite(&mut self, slug: &str) {
        let meta = self.settings.meta_mut(slug);
        meta.favorite = !meta.favorite;
        let now_fav = meta.favorite;
        self.settings.save();
        self.toast(
            ToastLevel::Info,
            if now_fav { "Added to Favorites" } else { "Removed from Favorites" },
        );
    }

    pub fn rescan(&mut self) {
        if self.demo_mode {
            self.toast(ToastLevel::Info, "Running in demo mode");
            return;
        }
        let prev_slug = self.selected.and_then(|i| self.games.get(i)).map(|g| g.slug().to_owned());
        self.games = library::scan_library(&self.settings);
        self.cover_cache.clear();
        self.hero_cache.clear();
        self.selected = prev_slug
            .and_then(|s| self.games.iter().position(|g| g.slug() == s))
            .or_else(|| (!self.games.is_empty()).then_some(0));
        self.toast(
            ToastLevel::Info,
            format!("Found {} game{}", self.games.len(), if self.games.len() == 1 { "" } else { "s" }),
        );
    }

    pub fn pick_extra_folder(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().set_title("Choose a games folder").pick_folder() {
            if !self.settings.extra_dirs.contains(&folder) {
                self.settings.extra_dirs.push(folder);
                self.settings.save();
            }
            self.rescan();
        }
    }

    pub fn pick_iso_files(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .set_title("Add raw game disc image (.iso)")
            .add_filter("Disc images", &["iso", "chd", "cue", "bin", "rvz", "gcm", "wbfs", "cso"])
            .pick_files()
        {
            self.add_iso_files(files);
        }
    }

    pub fn add_iso_files(&mut self, files: Vec<PathBuf>) {
        let mut added_last = None;
        for file in files {
            if library::is_disc_image(&file) {
                if !self.settings.iso_files.contains(&file) {
                    self.settings.iso_files.push(file.clone());
                }
                added_last = Some(file);
            }
        }
        if let Some(last) = added_last {
            self.settings.save();
            self.rescan();
            if let Some(pos) = self.games.iter().position(|g| g.iso_path.as_deref() == Some(last.as_path())) {
                self.select_game(pos);
            }
        }
    }

    pub fn remove_iso_file(&mut self, iso_path: &Path) {
        let before = self.settings.iso_files.len();
        self.settings.iso_files.retain(|p| p != iso_path);
        if self.settings.iso_files.len() != before {
            self.settings.save();
            self.rescan();
            if self.place == Place::Game {
                self.place = Place::Library;
            }
            self.toast(ToastLevel::Info, "Removed ISO from library (file kept on disk)");
        }
    }

    #[cfg(windows)]
    pub fn mount_iso_now(&mut self, idx: usize) {
        let Some(iso) = self.games.get(idx).and_then(|g| g.iso_path.clone()) else {
            self.toast(ToastLevel::Warning, "No ISO file found for this game");
            return;
        };
        match crate::virtual_runner::mount_iso(&iso) {
            Ok(m) => {
                let _ = open::that(&m.drive_root);
                self.toast(ToastLevel::Info, format!("Virtual CD mounted at {}", m.drive_root.display()));
            }
            Err(e) => self.toast(ToastLevel::Error, e),
        }
    }

    #[cfg(windows)]
    pub fn eject_iso_now(&mut self, idx: usize) {
        let Some(iso) = self.games.get(idx).and_then(|g| g.iso_path.clone()) else {
            return;
        };
        match crate::virtual_runner::dismount_iso(&iso) {
            Ok(()) => self.toast(ToastLevel::Info, "Ejected virtual CD"),
            Err(e) => self.toast(ToastLevel::Error, e),
        }
    }

    pub fn launch_game(&mut self, idx: usize, mode: LaunchMode, ctx: egui::Context) {
        if idx >= self.games.len() {
            return;
        }
        self.selected = Some(idx);
        self.launch_selected(mode, ctx);
    }

    pub fn launch_selected(&mut self, mode: LaunchMode, ctx: egui::Context) {
        let Some(idx) = self.selected.filter(|&i| i < self.games.len()) else { return };
        if self.running.as_ref().is_some_and(|r| r.is_running()) {
            self.toast(ToastLevel::Warning, "A game is already running");
            return;
        }
        let game = self.games[idx].clone();
        let profile = self.settings.effective_profile(game.slug());
        let install_first = mode == LaunchMode::Play && launcher::needs_install(&game, &profile);
        let mode = if install_first { LaunchMode::Install } else { mode };
        match launcher::build_plan(&game, &profile, &self.tools, mode) {
            Ok(plan) => match launcher::spawn(&game, mode, plan, ctx) {
                Ok(mut session) => {
                    session.then_play = install_first;
                    let doing = if install_first { "Installing" } else { "Starting" };
                    self.toast(ToastLevel::Info, format!("{doing} {}", game.title()));
                    self.running = Some(session);
                }
                Err(e) => self.toast(ToastLevel::Error, e),
            },
            Err(e) => self.toast(ToastLevel::Error, e),
        }
    }

    pub fn stop_running(&mut self) {
        if let Some(run) = &self.running {
            run.stop();
            self.toast(ToastLevel::Warning, format!("Stopping {}", run.title));
        }
    }

    pub fn create_snapshot(&mut self, idx: usize, label: &str) {
        let Some(game) = self.games.get(idx).cloned() else { return };
        match saves::create(&game, label) {
            Ok(snap) => self.toast(
                ToastLevel::Info,
                format!("Saved snapshot \"{}\" ({} files)", snap.label, snap.files),
            ),
            Err(e) => self.toast(ToastLevel::Error, e),
        }
    }

    pub fn capture_screenshot(&mut self, slug: &str) {
        match screenshots::capture(slug, &self.tools) {
            Ok(path) => {
                self.shot_textures.remove(&path);
                self.hero_cache.remove(slug);
                self.toast(ToastLevel::Info, "Screenshot saved");
            }
            Err(e) => self.toast(ToastLevel::Error, e),
        }
    }

    pub fn import_screenshot(&mut self, slug: &str) {
        if let Some(file) = rfd::FileDialog::new()
            .set_title("Import screenshot")
            .add_filter("Images", &["png", "jpg", "jpeg"])
            .pick_file()
        {
            match screenshots::import_file(slug, &file) {
                Ok(_) => {
                    self.hero_cache.remove(slug);
                    self.toast(ToastLevel::Info, "Screenshot imported");
                }
                Err(e) => self.toast(ToastLevel::Error, e),
            }
        }
    }

    pub fn pick_cover_for(&mut self, slug: &str) {
        if let Some(file) = rfd::FileDialog::new()
            .set_title("Choose cover artwork")
            .add_filter("Images", &["png", "jpg", "jpeg", "ico"])
            .pick_file()
        {
            match artwork::set_cover(slug, &file) {
                Ok(_) => {
                    self.cover_cache.remove(slug);
                    self.toast(ToastLevel::Info, "Cover artwork updated");
                }
                Err(e) => self.toast(ToastLevel::Error, e),
            }
        }
    }

    pub fn pick_hero_for(&mut self, slug: &str) {
        if let Some(file) = rfd::FileDialog::new()
            .set_title("Choose hero banner image")
            .add_filter("Images", &["png", "jpg", "jpeg"])
            .pick_file()
        {
            self.set_hero_from_path(slug, &file);
        }
    }

    pub fn set_hero_from_path(&mut self, slug: &str, src: &Path) {
        match artwork::set_hero(slug, src) {
            Ok(_) => {
                self.hero_cache.remove(slug);
                self.toast(ToastLevel::Info, "Hero banner updated");
            }
            Err(e) => self.toast(ToastLevel::Error, e),
        }
    }

    pub fn clear_cover_for(&mut self, slug: &str) {
        match artwork::clear_cover(slug) {
            Ok(()) => {
                self.cover_cache.remove(slug);
                self.toast(ToastLevel::Info, "Reset cover artwork to default");
            }
            Err(e) => self.toast(ToastLevel::Error, e),
        }
    }

    pub fn clear_hero_for(&mut self, slug: &str) {
        match artwork::clear_hero(slug) {
            Ok(()) => {
                self.hero_cache.remove(slug);
                self.toast(ToastLevel::Info, "Reset hero banner to default");
            }
            Err(e) => self.toast(ToastLevel::Error, e),
        }
    }

    pub fn hero_cache_invalidate(&mut self, slug: &str) {
        self.hero_cache.remove(slug);
    }

    pub fn toast(&mut self, level: ToastLevel, text: impl Into<String>) {
        self.toasts.push(Toast {
            level,
            text: text.into(),
            until: self.now + 4.2,
        });
    }

    pub fn game_cover(&mut self, ctx: &egui::Context, idx: usize) -> Option<ArtAsset> {
        let game = self.games.get(idx)?;
        let slug = game.slug().to_owned();
        if !self.cover_cache.contains_key(&slug) {
            let asset = artwork::resolve_cover(game).and_then(|path| {
                let img = library::load_icon_image(&path)?;
                let is_icon = artwork::looks_like_icon(img.resolution());
                let accent = artwork::extract_accent(&img);
                let texture = ctx.load_texture(
                    format!("cover:{slug}:{}", path.display()),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                Some(ArtAsset { texture, is_icon, accent })
            });
            self.cover_cache.insert(slug.clone(), asset);
        }
        self.cover_cache.get(&slug).and_then(|o| o.clone())
    }

    pub fn game_hero(&mut self, ctx: &egui::Context, idx: usize) -> Option<ArtAsset> {
        let game = self.games.get(idx)?;
        let slug = game.slug().to_owned();
        if !self.hero_cache.contains_key(&slug) {
            let asset = artwork::resolve_hero(game).and_then(|path| {
                let img = library::load_icon_image(&path)?;
                let accent = artwork::extract_accent(&img);
                let texture = ctx.load_texture(
                    format!("hero:{slug}:{}", path.display()),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                Some(ArtAsset { texture, is_icon: false, accent })
            });
            self.hero_cache.insert(slug.clone(), asset);
        }
        self.hero_cache.get(&slug).and_then(|o| o.clone())
    }

    pub fn screenshot_texture(&mut self, ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
        if !self.shot_textures.contains_key(path) {
            let tex = library::load_icon_image(path).map(|img| {
                ctx.load_texture(
                    format!("shot:{}", path.display()),
                    img,
                    egui::TextureOptions::LINEAR,
                )
            });
            self.shot_textures.insert(path.to_path_buf(), tex);
        }
        self.shot_textures.get(path).and_then(|o| o.clone())
    }

    pub fn running_index(&self) -> Option<usize> {
        let slug = self.running.as_ref().filter(|r| r.is_running()).map(|r| r.slug.as_str())?;
        self.games.iter().position(|g| g.slug() == slug)
    }

    pub fn game_needs_install(&self, idx: usize) -> bool {
        let Some(game) = self.games.get(idx) else { return false };
        let profile = self.settings.effective_profile(game.slug());
        if profile.runtime_mode.is_vm() {
            return false;
        }
        matches!(game.manifest.platform, library::GamePlatform::WindowsPc | library::GamePlatform::Generic)
            && game.installed_exe.is_none()
            && game.manifest.installer.is_some()
            && profile.custom_exe.as_deref().is_none_or(|s| s.trim().is_empty())
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_kb = ctx.egui_wants_keyboard_input();
        let ctrl_k = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K));
        if ctrl_k && self.lightbox.is_none() && !self.show_log {
            self.palette_open = !self.palette_open;
            if self.palette_open {
                self.palette_query.clear();
                self.palette_cursor = 0;
                self.palette_just_opened = true;
            }
            return;
        }
        if !wants_kb
            && !self.palette_open
            && !self.configure_open
            && !self.show_log
            && self.lightbox.is_none()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Slash))
        {
            self.palette_open = true;
            self.palette_query.clear();
            self.palette_cursor = 0;
            self.palette_just_opened = true;
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.lightbox.is_some() {
                self.lightbox = None;
            } else if self.show_log {
                self.show_log = false;
            } else if self.palette_open {
                self.palette_open = false;
            } else if self.configure_open {
                self.configure_open = false;
            } else if self.place == Place::Game && !wants_kb {
                self.go_back();
            }
        }
    }

    fn poll_running(&mut self, ctx: &egui::Context) {
        let finished = self.running.as_ref().is_some_and(|r| !r.is_running());
        if !finished {
            return;
        }
        let Some(session) = self.running.take() else { return };
        self.last_log = session.log_snapshot();
        let elapsed = session.elapsed_secs();
        let exit = session.exit_code.lock().ok().and_then(|g| *g).filter(|_| !session.was_cancelled());

        if session.mode == LaunchMode::Play && !self.demo_mode {
            let meta = self.settings.meta_mut(&session.slug);
            meta.playtime_secs = meta.playtime_secs.saturating_add(elapsed);
            meta.last_played_unix = Some(saves::now_unix());
            meta.launch_count = meta.launch_count.saturating_add(1);
            self.settings.save();
        }
        if !self.demo_mode
            && let Some(pos) = self.games.iter().position(|g| g.slug() == session.slug)
        {
            let refreshed = if self.games[pos].standalone_iso {
                self.games[pos]
                    .iso_path
                    .as_deref()
                    .and_then(library::load_iso_file)
            } else {
                library::load_game_dir(&self.games[pos].dir)
            };
            if let Some(mut refreshed) = refreshed {
                if let Some(ov) = self.settings.games.get(refreshed.slug()).and_then(|m| m.platform_override) {
                    refreshed.manifest.platform = ov;
                }
                self.games[pos] = refreshed;
            }
            if session.then_play && !session.was_cancelled() && !self.games[pos].copy_protected {
                if self.games[pos].installed_exe.is_some() {
                    self.selected = Some(pos);
                    self.launch_selected(LaunchMode::Play, ctx.clone());
                } else {
                    self.toast(
                        ToastLevel::Warning,
                        format!(
                            "{} was not installed — check the launch log if you finished its installer",
                            session.title
                        ),
                    );
                }
                return;
            }
        }
        match exit {
            Some(0) => self.toast(ToastLevel::Info, format!("{} closed", session.title)),
            Some(code) => self.toast(
                ToastLevel::Warning,
                format!("{} exited (code {code}) — check launch log if needed", session.title),
            ),
            None => self.toast(ToastLevel::Warning, format!("{} stopped", session.title)),
        }
    }

    fn apply_looks(&mut self, ctx: &egui::Context) {
        let id = match self.looks.theme.as_str() {
            "system" if ctx.input(|i| i.raw.system_theme) == Some(egui::Theme::Light) => "light",
            "system" => "dark",
            id => id,
        };
        let tokens = theme::resolve(id, self.looks.accent);
        if self.applied != Some(tokens) {
            theme::apply(ctx, tokens);
            self.applied = Some(tokens);
        }
        if (ctx.zoom_factor() - self.looks.zoom).abs() > 0.001 {
            ctx.set_zoom_factor(self.looks.zoom);
        }
        if self.looks != self.saved_looks && !self.demo_mode && self.shot.is_none() {
            self.saved_looks = self.looks.clone();
            self.looks.save();
        }
    }

    fn take_picture(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone().filter(|_| !self.shot_sent) else { return };
        ctx.request_repaint();
        if ctx.input(|i| i.time) <= self.shot_after {
            return;
        }
        self.shot_sent = true;
        let ctx2 = ctx.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(
            move |picture| {
                let [width, height] = picture.resolution();
                let bytes: Vec<u8> = picture.pixels().iter().flat_map(|p| p.to_array()).collect();
                if let Err(error) =
                    image::save_buffer(&path, &bytes, width as u32, height as u32, image::ColorType::Rgba8)
                {
                    eprintln!("mr-player: {}: {error}", path.display());
                }
                ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
            },
        )));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.now = ctx.input(|i| i.time);
        self.apply_looks(&ctx);
        self.poll_running(&ctx);
        self.handle_shortcuts(&ctx);

        // Support dropping raw `.iso` / disc images OR game folders directly onto the window
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_owned())
                .collect()
        });
        if !dropped.is_empty() {
            let mut dirs = Vec::new();
            let mut isos = Vec::new();
            for p in dropped {
                if p.is_dir() {
                    dirs.push(p);
                } else if library::is_disc_image(&p) {
                    isos.push(p);
                }
            }
            for dir in &dirs {
                if !self.settings.extra_dirs.contains(dir) {
                    self.settings.extra_dirs.push(dir.clone());
                }
            }
            if !isos.is_empty() {
                self.add_iso_files(isos);
            } else if !dirs.is_empty() {
                self.settings.save();
                self.rescan();
            }
        }

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, theme::t().base);

        let rail_w = if self.looks.rail_collapsed {
            shell::RAIL_SLIM
        } else {
            shell::RAIL_WIDE
        };
        let side = Rect::from_min_size(full.min, vec2(rail_w, full.height()));
        let stage = Rect::from_min_max(pos2(side.right(), full.top()), full.max);

        shell::sidebar(self, ui, side);
        shell::top_bar(self, ui, Rect::from_min_size(stage.min, vec2(stage.width(), shell::TOP)));

        let has_running = self.running.as_ref().is_some_and(|r| r.is_running());
        let dock_h = if has_running { shell::NOW_PLAYING_HEIGHT } else { 0.0 };
        let body = Rect::from_min_max(
            pos2(stage.left(), stage.top() + shell::TOP),
            pos2(stage.right(), stage.bottom() - dock_h),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt("page"));
        child.set_clip_rect(body);

        match self.place {
            Place::Home => pages::home::show(self, &mut child),
            Place::Library => pages::library::show(self, &mut child),
            Place::Game => pages::game::show(self, &mut child),
            Place::Settings => pages::settings::show(self, &mut child),
        }

        if has_running {
            let dock = Rect::from_min_max(pos2(stage.left(), body.bottom()), stage.max);
            shell::now_playing_dock(self, ui, dock);
        }

        let drawer_bounds = Rect::from_min_max(pos2(stage.left(), stage.top() + shell::TOP), stage.max);
        pages::configure::drawer(self, ui, drawer_bounds);
        shell::command_palette(self, &ctx);
        pages::game::log_modal(self, &ctx);
        pages::game::lightbox_modal(self, &ctx);
        shell::toasts(self, ui, body);
        shell::resize_edges(ui, full);
        self.take_picture(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(run) = &self.running {
            run.stop();
        }
    }
}
