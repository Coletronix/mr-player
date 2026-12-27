//! Phosphor Icons (MIT), exact v2 Regular/Fill code points matching Mr. Ripper.
#[allow(dead_code)]
macro_rules! icons {
    ($($name:ident = $code:literal;)*) => { $(#[allow(dead_code)] pub const $name: &str = $code;)* }
}

icons! {
    DISC = "\u{e564}";
    GAME_CONTROLLER = "\u{e26e}";
    PLAY = "\u{e3d0}";
    STOP = "\u{e46c}";
    FOLDER_OPEN = "\u{e256}";
    FOLDER_PLUS = "\u{e258}";
    X = "\u{e4f6}";
    CHECK = "\u{e182}";
    CHECK_CIRCLE = "\u{e184}";
    WARNING = "\u{e4e0}";
    WARNING_CIRCLE = "\u{e4e2}";
    INFO = "\u{e2ce}";
    GEAR = "\u{e270}";
    REFRESH = "\u{e094}";
    PLUS = "\u{e3d4}";
    MINUS = "\u{e32a}";
    SQUARE = "\u{e45e}";
    COPY = "\u{e1ca}";
    MORE = "\u{e1fe}";
    STACK = "\u{e466}";
    ARCHIVE = "\u{e00c}";
    STAR = "\u{e46a}";
    UNDO = "\u{e038}";
    FLOPPY_DISK = "\u{e248}";
    CAMERA = "\u{e10e}";
    IMAGE = "\u{e2ca}";
    MONITOR = "\u{e32e}";
    SLIDERS = "\u{e432}";
    FADERS = "\u{e228}";
    SPARKLE = "\u{e6a2}";
    GAUGE = "\u{e628}";
    CLOCK = "\u{e19a}";
    TRASH = "\u{e4a6}";
    WRENCH = "\u{e5d4}";
    TERMINAL = "\u{e47e}";
    SEARCH = "\u{e30c}";
    TELEVISION = "\u{e754}";
    DESKTOP = "\u{e560}";
    LIGHTNING = "\u{e2de}";
    DOWNLOAD = "\u{e20a}";
    UPLOAD = "\u{e4be}";
    HEART = "\u{e2a8}";
}
