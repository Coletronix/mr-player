//! Built-in `--demo` library for testing and screenshots without needing discs on disk.
use crate::config::{GameMeta, LauncherSettings, QuickPreset};
use crate::library::{GameEntry, GameManifest, GamePlatform};
use std::path::PathBuf;

pub fn fill(settings: &mut LauncherSettings) -> Vec<GameEntry> {
    let entries = vec![
        GameEntry {
            dir: PathBuf::from("/mnt/storage/Games/LEGO Island 2"),
            manifest: GameManifest {
                title: "LEGO Island 2".into(),
                slug: "lego-island-2".into(),
                platform: GamePlatform::WindowsPc,
                volume_label: "LEGO Island 2".into(),
                iso_file: "LEGO Island 2.iso".into(),
                disc_dir: Some("disc".into()),
                autorun: Some("browse.exe".into()),
                installer: Some("LEGO Island 2/Setup.exe".into()),
                executable: None,
                win_compat: "win98".into(),
                has_audio_tracks: false,
            },
            icon_path: None,
            root: PathBuf::new(),
            key: String::new(),
            iso_path: Some(PathBuf::from("/mnt/storage/Games/LEGO Island 2/LEGO Island 2.iso")),
            has_disc_dir: true,
            size_bytes: 618_000_000,
            wine_prefix: Some(PathBuf::from("/home/connor/.local/share/mr-ripper/games/lego-island-2/prefix")),
            installed_exe: Some("Program Files/LEGO Media/Games/LEGO Island 2/LEGO Island 2.exe".into()),
            installed_args: String::new(),
            copy_protected: false,
            bad_sectors: None,
            more_discs: Vec::new(),
            standalone_iso: false,
            safedisc_on_disc: false,
            demo: true,
        },
        GameEntry {
            dir: PathBuf::from("/mnt/storage/Games/Command & Conquer Red Alert"),
            manifest: GameManifest {
                title: "Command & Conquer: Red Alert".into(),
                slug: "red-alert".into(),
                platform: GamePlatform::DosPc,
                volume_label: "CD1".into(),
                iso_file: "Red Alert.iso".into(),
                disc_dir: Some("disc".into()),
                autorun: None,
                installer: Some("INSTALL/SETUP.EXE".into()),
                executable: Some("RA.EXE".into()),
                win_compat: String::new(),
                has_audio_tracks: false,
            },
            icon_path: None,
            root: PathBuf::new(),
            key: String::new(),
            iso_path: Some(PathBuf::from("/mnt/storage/Games/Command & Conquer Red Alert/Red Alert.iso")),
            has_disc_dir: true,
            size_bytes: 542_000_000,
            wine_prefix: None,
            installed_exe: None,
            installed_args: String::new(),
            copy_protected: false,
            bad_sectors: None,
            more_discs: Vec::new(),
            standalone_iso: false,
            safedisc_on_disc: false,
            demo: true,
        },
        GameEntry {
            dir: PathBuf::from("/mnt/storage/Games/Gran Turismo 2"),
            manifest: GameManifest {
                title: "Gran Turismo 2".into(),
                slug: "gran-turismo-2".into(),
                platform: GamePlatform::PlayStation,
                volume_label: "SCUS_94455".into(),
                iso_file: "Gran Turismo 2.iso".into(),
                disc_dir: None,
                autorun: None,
                installer: None,
                executable: None,
                win_compat: String::new(),
                has_audio_tracks: true,
            },
            icon_path: None,
            root: PathBuf::new(),
            key: String::new(),
            iso_path: Some(PathBuf::from("/mnt/storage/Games/Gran Turismo 2/Gran Turismo 2.iso")),
            has_disc_dir: false,
            size_bytes: 684_000_000,
            wine_prefix: None,
            installed_exe: None,
            installed_args: String::new(),
            copy_protected: false,
            bad_sectors: None,
            more_discs: Vec::new(),
            standalone_iso: false,
            safedisc_on_disc: false,
            demo: true,
        },
        GameEntry {
            dir: PathBuf::from("/mnt/storage/Games/Metroid Prime"),
            manifest: GameManifest {
                title: "Metroid Prime".into(),
                slug: "metroid-prime".into(),
                platform: GamePlatform::GameCube,
                volume_label: "GM8E01".into(),
                iso_file: "Metroid Prime.iso".into(),
                disc_dir: None,
                autorun: None,
                installer: None,
                executable: None,
                win_compat: String::new(),
                has_audio_tracks: false,
            },
            icon_path: None,
            root: PathBuf::new(),
            key: String::new(),
            iso_path: Some(PathBuf::from("/mnt/storage/Games/Metroid Prime/Metroid Prime.iso")),
            has_disc_dir: false,
            size_bytes: 1_459_978_240,
            wine_prefix: None,
            installed_exe: None,
            installed_args: String::new(),
            copy_protected: false,
            bad_sectors: None,
            more_discs: Vec::new(),
            standalone_iso: false,
            safedisc_on_disc: false,
            demo: true,
        },
    ];

    let mut lego = GameMeta {
        favorite: true,
        playtime_secs: 5_420,
        last_played_unix: Some(1_766_850_000),
        launch_count: 7,
        use_custom_profile: true,
        notes: "Tip: Use 4:3 or dgVoodoo 2 at 1080p for crisp HUD scaling. Completed Adventurers' Island — heading to Castle Island next.".into(),
        ..Default::default()
    };
    lego.profile.apply_preset(QuickPreset::Balanced);
    settings.games.insert("lego-island-2".into(), lego);

    let mut ra = GameMeta {
        favorite: false,
        playtime_secs: 2_190,
        last_played_unix: Some(1_766_500_000),
        launch_count: 3,
        use_custom_profile: true,
        ..Default::default()
    };
    ra.profile.apply_preset(QuickPreset::AuthenticCrt);
    settings.games.insert("red-alert".into(), ra);

    let mut mp = GameMeta {
        favorite: true,
        playtime_secs: 14_820,
        last_played_unix: Some(1_766_800_000),
        launch_count: 11,
        use_custom_profile: true,
        ..Default::default()
    };
    mp.profile.apply_preset(QuickPreset::HighDef);
    settings.games.insert("metroid-prime".into(), mp);

    entries
}
