//! Phosphor Icons (MIT), verified v2 Regular/Fill code points from bundled `Phosphor.ttf`.
macro_rules! icons {
    ($($name:ident = $code:literal;)*) => { $(pub const $name: &str = $code;)* }
}

icons! {
    // Navigation & chrome
    HOUSE = "\u{e2c2}";
    BOOKS = "\u{e758}";
    SIDEBAR = "\u{ec24}";
    ARROW_LEFT = "\u{e058}";
    SEARCH = "\u{e30c}";
    GEAR = "\u{e270}";
    MORE = "\u{e1fe}";
    X = "\u{e4f6}";
    MINUS = "\u{e32a}";
    SQUARE = "\u{e45e}";
    COPY = "\u{e1ca}";

    // Library views & sorting
    SQUARES_FOUR = "\u{e464}";
    LIST_BULLETS = "\u{e2f2}";
    SORT = "\u{e444}";

    // Platforms & media
    DISC = "\u{e564}";
    GAME_CONTROLLER = "\u{e26e}";
    MONITOR = "\u{e32e}";
    DESKTOP = "\u{e560}";
    HARD_DRIVE = "\u{e29e}";

    // Playback & actions
    PLAY = "\u{e3d0}";
    STOP = "\u{e46c}";
    FOLDER_OPEN = "\u{e256}";
    FOLDER_PLUS = "\u{e258}";
    REFRESH = "\u{e094}";
    TRASH = "\u{e4a6}";
    UNDO = "\u{e08a}";

    // Features: saves, media, artwork, settings
    STAR = "\u{e46a}";
    FLOPPY_DISK = "\u{e248}";
    CAMERA = "\u{e10e}";
    IMAGE = "\u{e2cc}";
    IMAGES = "\u{e836}";
    PALETTE = "\u{e6c8}";
    SLIDERS_H = "\u{e434}";
    SPARKLE = "\u{e6a2}";
    CLOCK = "\u{e19a}";
    WRENCH = "\u{e5d4}";
    TERMINAL = "\u{eae8}";
    EYE = "\u{e220}";

    // Status
    CHECK_CIRCLE = "\u{e184}";
    WARNING = "\u{e4e0}";
    WARNING_CIRCLE = "\u{e4e2}";
    INFO = "\u{e2ce}";
}
