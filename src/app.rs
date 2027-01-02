//! Top-level application state, library syncing, playtime tracking, and frame loop.
use crate::config::{LauncherSettings, Looks};
use crate::launcher::{self, LaunchMode, LogKind, LogLine, RunningSession};
use crate::kit;
use crate::library::{self, GameEntry};
use crate::pages;
use crate::saves;
use crate::screenshots;
use crate::shell;
use crate::theme;
use crate::tools::Tools;
use crate::{Args, demo};
use eframe::egui::{self, Rect, Ui, UiBuilder, pos2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Game,
    Library,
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

/// A search through the library folders that is still going on.
struct Scan {
    news: mpsc::Receiver<News>,
    waiting_for: Vec<PathBuf>,
    started: std::time::Instant,
    /// Say how many games there are when it is done.
    announce: bool,
}

enum News {
    Found(PathBuf, library::Found),
    Size(PathBuf, u64),
}

pub struct App {
    pub settings: LauncherSettings,
    pub looks: Looks,
    saved_looks: Looks,
    pub tools: Tools,
    pub games: Vec<GameEntry>,
    pub selected: Option<usize>,
    pub place: Place,
    pub game_tab: pages::game::GameTab,
    pub library_filter: pages::library::Filter,
    pub settings_page: pages::settings::Page,
    pub search_query: String,
    pub snapshot_label: String,
    pub running: Option<RunningSession>,
    pub last_log: Vec<LogLine>,
    pub show_log: bool,
    /// Ask before closing the window ends a running game.
    asking_to_close: bool,
    pub lightbox: Option<PathBuf>,
    pub toasts: Vec<Toast>,
    pub demo_mode: bool,
    icon_textures: HashMap<PathBuf, egui::TextureHandle>,
    pub shot_textures: HashMap<PathBuf, Option<egui::TextureHandle>>,
    now: f64,
    shot: Option<PathBuf>,
    shot_after: f64,
    shot_sent: bool,
    /// Name of a game to start once the window is open.
    play_first: Option<String>,
    /// Name of a game to show once it has been found.
    select_first: Option<String>,
    /// Show the game itself if the library turns out to hold just one.
    open_only_game: bool,
    scan: Option<Scan>,
    loose: Vec<(PathBuf, String)>,
    /// What is wrong in each library folder.
    pub problems: Vec<(PathBuf, String)>,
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
        // Set detected display resolution as initial default if settings file did not exist yet
        if !args.demo && !crate::config::config_dir().join("settings.json").is_file()
            && let Some((w, h)) = tools.display_res {
                settings.defaults.output_width = w;
                settings.defaults.output_height = h;
            }

        let games = if args.demo { demo::fill(&mut settings) } else { Vec::new() };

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

        let wanted = args.game.as_deref().and_then(|name| library::find_by_name(&games, name));
        let selected = wanted.or_else(|| (!games.is_empty()).then_some(0));

        let place = match args.view.as_deref() {
            Some("library") => Place::Library,
            Some("settings") => Place::Settings,
            Some("game") => Place::Game,
            _ => Place::Library,
        };

        let game_tab = match args.tab.as_deref() {
            Some("graphics") => pages::game::GameTab::Graphics,
            Some("saves") => pages::game::GameTab::Saves,
            Some("files") => pages::game::GameTab::Files,
            _ => pages::game::GameTab::Display,
        };

        let mut app = Self {
            settings,
            looks,
            saved_looks,
            tools,
            games,
            selected,
            place,
            game_tab,
            library_filter: pages::library::Filter::default(),
            settings_page: pages::settings::Page::default(),
            search_query: String::new(),
            snapshot_label: String::new(),
            running: None,
            last_log: Vec::new(),
            show_log: false,
            asking_to_close: false,
            lightbox: None,
            toasts: Vec::new(),
            demo_mode: args.demo,
            icon_textures: HashMap::new(),
            shot_textures: HashMap::new(),
            now: 0.0,
            shot: args.shot,
            shot_after: args.shot_after,
            shot_sent: false,
            play_first: args.game.clone().filter(|_| args.play),
            select_first: args.game,
            open_only_game: args.view.is_none(),
            scan: None,
            loose: Vec::new(),
            problems: Vec::new(),
            applied: None,
        };
        if !app.demo_mode {
            app.start_scan(&cc.egui_ctx);
        }
        app
    }

    pub fn select_game(&mut self, idx: usize) {
        if idx < self.games.len() {
            self.selected = Some(idx);
            self.place = Place::Game;
        }
    }

    pub fn rescan(&mut self, ctx: &egui::Context) {
        if self.demo_mode {
            self.toast(ToastLevel::Info, "Running in demo mode");
            return;
        }
        self.start_scan(ctx);
        if let Some(scan) = &mut self.scan {
            scan.announce = true;
        }
    }

    /// Searches every library folder on a thread of its own: one on a network drive can be slow or
    /// never answer, which must hold up neither the window nor the other folders.
    fn start_scan(&mut self, ctx: &egui::Context) {
        let roots = self.settings.library_dirs();
        self.games.retain(|g| roots.contains(&g.root));
        self.problems.retain(|(root, _)| roots.contains(root));
        self.loose.retain(|(iso, _)| roots.iter().any(|root| iso.parent() == Some(root)));
        self.keep_selection(None);
        let (send, news) = mpsc::channel();
        for root in roots.clone() {
            let (send, ctx) = (send.clone(), ctx.clone());
            std::thread::spawn(move || {
                let tell = |news| {
                    let heard = send.send(news).is_ok();
                    ctx.request_repaint();
                    heard
                };
                let found = library::scan_folder(&root);
                let dirs: Vec<PathBuf> = found.games.iter().map(|g| g.dir.clone()).collect();
                if tell(News::Found(root, found)) {
                    for dir in dirs {
                        let size = library::folder_size(&dir, 0);
                        tell(News::Size(dir, size));
                    }
                }
            });
        }
        self.scan = Some(Scan { news, waiting_for: roots, started: std::time::Instant::now(), announce: false });
    }

    /// Library folders that have not answered yet, and for how many seconds.
    pub fn scanning(&self) -> Option<(&[PathBuf], u64)> {
        let scan = self.scan.as_ref().filter(|s| !s.waiting_for.is_empty())?;
        Some((&scan.waiting_for, scan.started.elapsed().as_secs()))
    }

    /// Keeps the selected game selected after the list has changed.
    fn keep_selection(&mut self, slug: Option<String>) {
        self.selected = slug
            .and_then(|s| self.games.iter().position(|g| g.slug() == s))
            .or(self.selected.filter(|&i| i < self.games.len()))
            .or_else(|| (!self.games.is_empty()).then_some(0));
    }

    fn poll_scan(&mut self, ctx: &egui::Context) {
        let Some(mut scan) = self.scan.take() else { return };
        while let Ok(news) = scan.news.try_recv() {
            match news {
                News::Size(dir, size) => {
                    if let Some(game) = self.games.iter_mut().find(|g| g.dir == dir) {
                        game.size_bytes = size;
                    }
                }
                News::Found(root, mut found) => {
                    let slug = self.selected.and_then(|i| self.games.get(i)).map(|g| g.slug().to_owned());
                    for game in &mut found.games {
                        let old = self.games.iter().find(|g| g.dir == game.dir);
                        game.size_bytes = old.map_or(0, |g| g.size_bytes);
                        game.root.clone_from(&root);
                    }
                    self.games.retain(|g| g.root != root);
                    // A folder can be reached through two library folders.
                    found.games.retain(|new| self.games.iter().all(|g| g.dir != new.dir));
                    self.games.append(&mut found.games);
                    self.games.sort_by_key(|g| g.title().to_lowercase());
                    self.loose.retain(|(iso, _)| iso.parent() != Some(&root));
                    self.loose.append(&mut found.loose);
                    library::assign_discs(&mut self.games, &self.loose);
                    self.problems.retain(|(folder, _)| *folder != root);
                    self.problems.extend(found.problems.into_iter().map(|text| (root.clone(), text)));
                    self.icon_textures.clear();
                    self.keep_selection(slug);
                    scan.waiting_for.retain(|folder| *folder != root);
                    if scan.waiting_for.is_empty() {
                        let count = self.games.len();
                        if scan.announce {
                            self.toast(ToastLevel::Info, format!("Found {count} game{}", if count == 1 { "" } else { "s" }));
                        }
                        if std::mem::take(&mut self.open_only_game) && count == 1 && self.place == Place::Library {
                            self.place = Place::Game;
                        }
                    }
                }
            }
        }
        if !scan.waiting_for.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        self.scan = Some(scan);
        if let Some(idx) = self.select_first.as_deref().and_then(|name| library::find_by_name(&self.games, name)) {
            self.selected = Some(idx);
            self.select_first = None;
        }
        self.start_first(ctx);
    }

    /// Starts the game named on the command line as soon as it has been found.
    fn start_first(&mut self, ctx: &egui::Context) {
        let Some(name) = self.play_first.take() else { return };
        if let Some(idx) = library::find_by_name(&self.games, &name) {
            self.selected = Some(idx);
            self.launch_selected(LaunchMode::Play, ctx.clone());
        } else if self.scanning().is_some() {
            self.play_first = Some(name);
        } else {
            self.toast(ToastLevel::Error, format!("No game called \"{name}\" was found"));
        }
    }

    pub fn pick_extra_folder(&mut self, ctx: &egui::Context) {
        if let Some(folder) = rfd::FileDialog::new().set_title("Choose a games folder").pick_folder() {
            if !self.settings.extra_dirs.contains(&folder) {
                self.settings.extra_dirs.push(folder);
                self.settings.save();
            }
            self.rescan(ctx);
        }
    }

    pub fn launch_selected(&mut self, mode: LaunchMode, ctx: egui::Context) {
        let Some(idx) = self.selected.filter(|&i| i < self.games.len()) else { return };
        if let Some(run) = self.running.as_ref().filter(|r| r.is_running()) {
            let text = format!("{} is still running. Close it first, or press Stop game on its page.", run.title);
            self.toast(ToastLevel::Warning, text);
            return;
        }
        let game = self.games[idx].clone();
        let profile = self.settings.effective_profile(game.slug());
        // A game that is not installed yet runs its installer first, on the normal desktop.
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
                Ok(_) => self.toast(ToastLevel::Info, "Screenshot imported"),
                Err(e) => self.toast(ToastLevel::Error, e),
            }
        }
    }

    pub fn toast(&mut self, level: ToastLevel, text: impl Into<String>) {
        let text = text.into();
        // Long enough to read it.
        let until = self.now + 4.2 + text.len() as f64 / 20.0;
        self.toasts.push(Toast { level, text, until });
    }

    /// Shows what went wrong around a launch, which would otherwise only be in its log.
    fn show_alerts(&mut self) {
        let alerts = self.running.as_ref().map(RunningSession::new_alerts).unwrap_or_default();
        for line in alerts {
            let level = if line.kind == LogKind::Error { ToastLevel::Error } else { ToastLevel::Warning };
            self.toast(level, line.text);
        }
    }

    pub fn game_icon_texture(&mut self, ctx: &egui::Context, idx: usize) -> Option<egui::TextureHandle> {
        let game = self.games.get(idx)?;
        let (dir, icon) = (game.dir.clone(), game.icon.clone()?);
        let texture = self.icon_textures.entry(dir).or_insert_with_key(|dir| {
            ctx.load_texture(format!("icon:{}", dir.display()), (*icon).clone(), egui::TextureOptions::LINEAR)
        });
        Some(texture.clone())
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

    fn poll_running(&mut self, ctx: &egui::Context) {
        let finished = self.running.as_ref().is_some_and(|r| !r.is_running());
        self.show_alerts();
        if !finished {
            return;
        }
        let Some(session) = self.running.take() else { return };
        self.last_log = session.log_snapshot();
        let code = session.exit_code.lock().ok().and_then(|g| *g);
        let exit = code.filter(|_| !session.was_cancelled());
        if code.is_some() {
            self.record_play(&session.slug, session.mode, session.elapsed_secs());
        }
        // Re-scan this game's prefix/installed_exe in case an install just completed.
        if !self.demo_mode
            && let Some(pos) = self.games.iter().position(|g| g.slug() == session.slug) {
                let dir = self.games[pos].dir.clone();
                if let Some(mut refreshed) = library::load_game_dir(&dir) {
                    refreshed.more_discs = std::mem::take(&mut self.games[pos].more_discs);
                    refreshed.size_bytes = self.games[pos].size_bytes;
                    refreshed.root.clone_from(&self.games[pos].root);
                    self.games[pos] = refreshed;
                }
                if session.then_play && exit.is_some() && !self.games[pos].copy_protected {
                    if self.games[pos].installed_exe.is_some() {
                        self.selected = Some(pos);
                        self.launch_selected(LaunchMode::Play, ctx.clone());
                    } else {
                        self.toast(
                            ToastLevel::Warning,
                            format!("{} was not installed — check the launch log if you finished its installer", session.title),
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
            None if session.was_cancelled() => self.toast(ToastLevel::Info, format!("{} stopped", session.title)),
            // It never started, and the alert above says why.
            None => {}
        }
    }

    /// Closing the window ends the running game, which may not have been saved.
    fn confirm_close(&mut self, ctx: &egui::Context) {
        let title = self.running.as_ref().filter(|r| r.is_running()).map(|r| r.title.clone());
        let Some(title) = title else {
            if std::mem::take(&mut self.asking_to_close) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        };
        if ctx.input(|i| i.viewport().close_requested()) && !self.asking_to_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.asking_to_close = true;
        }
        if !self.asking_to_close {
            return;
        }
        let answer = egui::Modal::new(egui::Id::unique("close modal")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(egui::RichText::new(format!("{title} is still running")).font(theme::semibold(16.0)));
            ui.add_space(4.0);
            kit::dim(ui, "Closing Mr. Player ends it. Anything you have not saved in the game is lost.");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let stay = kit::button(ui, crate::icons::PLAY, "Keep playing").clicked();
                let end = kit::danger_button(ui, crate::icons::X, "End game and close", vec2(190.0, 32.0), true).clicked();
                (stay, end)
            })
            .inner
        });
        let (stay, end) = answer.inner;
        if end {
            self.stop_running();
        } else if stay || answer.should_close() {
            self.asking_to_close = false;
        }
    }

    fn record_play(&mut self, slug: &str, mode: LaunchMode, seconds: u64) {
        if mode != LaunchMode::Play || self.demo_mode {
            return;
        }
        let meta = self.settings.meta_mut(slug);
        meta.playtime_secs = meta.playtime_secs.saturating_add(seconds);
        meta.last_played_unix = Some(saves::now_unix());
        meta.launch_count = meta.launch_count.saturating_add(1);
        self.settings.save();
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
        self.poll_running(&ui.ctx().clone());
        self.poll_scan(&ctx);

        // Support dropping game folders onto the window
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_owned())
                .filter(|p| p.is_dir())
                .collect()
        });
        if !dropped.is_empty() {
            for dir in dropped {
                if !self.settings.extra_dirs.contains(&dir) {
                    self.settings.extra_dirs.push(dir);
                }
            }
            self.settings.save();
            self.rescan(&ctx);
        }

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, theme::t().base);
        let side = Rect::from_min_size(full.min, vec2(shell::SIDEBAR, full.height()));
        let page = Rect::from_min_max(pos2(side.right(), full.top()), full.max);

        shell::sidebar(self, ui, side);
        shell::top_strip(ui, Rect::from_min_size(page.min, vec2(page.width(), shell::TOP)));
        let body = Rect::from_min_max(page.min + vec2(0.0, shell::TOP), page.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt("page"));
        child.set_clip_rect(body);

        match self.place {
            Place::Game => pages::game::show(self, &mut child),
            Place::Library => pages::library::show(self, &mut child),
            Place::Settings => pages::settings::show(self, &mut child),
        }

        pages::game::log_modal(self, &ctx);
        pages::game::lightbox_modal(self, &ctx);
        self.confirm_close(&ctx);
        shell::toasts(self, ui, body);
        shell::resize_edges(ui, full);
        self.take_picture(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(run) = self.running.take() {
            if run.is_running() {
                run.stop();
            }
            self.record_play(&run.slug, run.mode, run.elapsed_secs());
        }
    }
}
