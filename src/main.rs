#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! Mr. Player — companion game launcher for games ripped with Mr. Ripper.

mod app;
mod artwork;
mod config;
mod demo;
mod icons;
mod iso;
mod iso_files;
mod kit;
mod launcher;
mod library;
mod pages;
mod saves;
mod screenshots;
mod shell;
mod theme;
mod tools;
#[cfg(windows)]
mod virtual_runner;
#[cfg(not(windows))]
mod wine;
// Built separately by build.rs; part of this program only for its tests.
#[cfg(all(test, target_os = "linux"))]
#[allow(dead_code)]
mod virtual_cd;

use eframe::egui;
use std::path::PathBuf;

#[derive(Default)]
pub struct Args {
    pub demo: bool,
    pub shot: Option<PathBuf>,
    pub shot_after: f64,
    pub theme: Option<String>,
    pub accent: Option<u32>,
    pub view: Option<String>,
    pub tab: Option<String>,
    pub game: Option<String>,
    /// Start the game named by `game` right away.
    pub play: bool,
    pub configure: bool,
    pub palette: bool,
    pub size: Option<[f32; 2]>,
}

fn parse_args() -> Result<Args, String> {
    let mut parsed = Args { shot_after: 1.0, ..Default::default() };
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        let mut value = || {
            args.next()
                .map(|v| v.to_string_lossy().into_owned())
                .ok_or_else(|| format!("{text} needs a value"))
        };
        match text.as_str() {
            "--demo" => parsed.demo = true,
            "--configure" => parsed.configure = true,
            "--palette" => parsed.palette = true,
            "--shot" => parsed.shot = Some(value()?.into()),
            "--shot-after" => parsed.shot_after = value()?.parse().map_err(|_| "--shot-after takes seconds")?,
            "--theme" => parsed.theme = Some(value()?),
            "--accent" => {
                parsed.accent = Some(
                    u32::from_str_radix(value()?.trim_start_matches('#'), 16)
                        .map_err(|_| "--accent takes rrggbb")?,
                );
            }
            "--view" => parsed.view = Some(value()?),
            "--tab" => parsed.tab = Some(value()?),
            "--game" => parsed.game = Some(value()?),
            "--play" => {
                parsed.game = Some(value()?);
                parsed.view = Some("game".into());
                parsed.play = true;
            }
            "--size" => {
                let size = value()?;
                let (w, h) = size.split_once('x').ok_or("--size takes WIDTHxHEIGHT")?;
                parsed.size = Some([
                    w.parse().map_err(|_| "bad width")?,
                    h.parse().map_err(|_| "bad height")?,
                ]);
            }
            "--help" | "-h" => {
                println!(
                    "mr-player [--demo] [--theme ID] [--view home|library|game|settings] [--game NAME] [--play NAME] [--configure]"
                );
                std::process::exit(0);
            }
            "--version" => {
                println!("mr-player {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(parsed)
}

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args = parse_args().unwrap_or_else(|error| {
        eprintln!("mr-player: {error}");
        std::process::exit(2);
    });

    let icon = image::load_from_memory(include_bytes!("../assets/icon-256.png"))
        .map(|i| i.to_rgba8())
        .ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Mr. Player")
        .with_app_id("mr-player")
        .with_inner_size(args.size.unwrap_or([1280.0, 820.0]))
        .with_min_inner_size([860.0, 560.0]);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(egui::IconData {
            width: icon.width(),
            height: icon.height(),
            rgba: icon.into_raw(),
        });
    }

    viewport = if cfg!(target_os = "macos") {
        viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
    } else {
        viewport.with_decorations(false)
    };

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "mr-player",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc, args)))),
    )
}
