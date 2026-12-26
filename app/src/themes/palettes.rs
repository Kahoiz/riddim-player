//! The colours each theme is made of.

use eframe::egui::Color32;

pub struct Colors {
    pub is_dark: bool,
    pub background: Color32,
    /// Behind text that is typed.
    pub field: Color32,
    /// Where a cover is missing.
    pub placeholder: Color32,
    pub button: Color32,
    /// What a slider runs along.
    pub slider: Color32,
    pub hovered: Color32,
    pub selected: Color32,
    pub line: Color32,
    pub text: Color32,
    /// Artists, albums and everything else beside the point.
    pub weak: Color32,
    pub button_text: Color32,
    /// Titles, and what the pointer is on.
    pub strong: Color32,
    pub accent: Color32,
    /// Behind the choice that is made, and the text on it.
    pub chosen: Color32,
    pub chosen_text: Color32,
    pub problem: Color32,
}

pub const DARK: Colors = Colors {
    is_dark: true,
    background: Color32::from_gray(27),
    field: Color32::from_gray(10),
    placeholder: Color32::from_gray(32),
    button: Color32::from_gray(50),
    slider: Color32::from_gray(60),
    hovered: Color32::from_gray(56),
    selected: Color32::from_gray(40),
    line: Color32::from_gray(60),
    text: Color32::from_gray(165),
    weak: Color32::from_gray(132),
    button_text: Color32::from_gray(215),
    strong: Color32::WHITE,
    accent: Color32::from_rgb(64, 160, 255),
    chosen: Color32::from_rgb(0, 92, 128),
    chosen_text: Color32::from_rgb(192, 222, 255),
    problem: Color32::from_rgb(255, 170, 80),
};

pub const LIGHT: Colors = Colors {
    is_dark: false,
    background: Color32::from_gray(250),
    field: Color32::from_gray(234),
    placeholder: Color32::from_gray(228),
    button: Color32::from_gray(226),
    slider: Color32::from_gray(214),
    hovered: Color32::from_gray(236),
    selected: Color32::from_gray(224),
    line: Color32::from_gray(208),
    text: Color32::from_gray(70),
    weak: Color32::from_gray(110),
    button_text: Color32::from_gray(60),
    strong: Color32::from_gray(15),
    accent: Color32::from_rgb(0, 102, 214),
    chosen: Color32::from_rgb(184, 216, 255),
    chosen_text: Color32::from_rgb(0, 62, 140),
    problem: Color32::from_rgb(176, 80, 0),
};

/// Mocha, from <https://catppuccin.com/palette>.
pub const CATPPUCCIN: Colors = Colors {
    is_dark: true,
    background: Color32::from_rgb(30, 30, 46),
    field: Color32::from_rgb(17, 17, 27),
    placeholder: Color32::from_rgb(49, 50, 68),
    button: Color32::from_rgb(49, 50, 68),
    slider: Color32::from_rgb(69, 71, 90),
    hovered: Color32::from_rgb(69, 71, 90),
    selected: Color32::from_rgb(49, 50, 68),
    line: Color32::from_rgb(69, 71, 90),
    text: Color32::from_rgb(166, 173, 200),
    weak: Color32::from_rgb(147, 153, 178),
    button_text: Color32::from_rgb(186, 194, 222),
    strong: Color32::from_rgb(205, 214, 244),
    accent: Color32::from_rgb(203, 166, 247),
    chosen: Color32::from_rgb(88, 91, 112),
    chosen_text: Color32::from_rgb(205, 214, 244),
    problem: Color32::from_rgb(250, 179, 135),
};

/// For screens where black is off.
pub const BLACK: Colors = Colors {
    is_dark: true,
    background: hex(0x000000),
    field: hex(0x121212),
    placeholder: hex(0x181818),
    button: hex(0x262626),
    slider: hex(0x383838),
    hovered: hex(0x2c2c2c),
    selected: hex(0x1c1c1c),
    line: hex(0x303030),
    text: hex(0xa5a5a5),
    weak: hex(0x8a8a8a),
    button_text: hex(0xd7d7d7),
    strong: hex(0xffffff),
    accent: hex(0x40a0ff),
    chosen: hex(0x005c80),
    chosen_text: hex(0xc0deff),
    problem: hex(0xffaa50),
};

/// Latte, from <https://catppuccin.com/palette>, with darker text.
pub const CATPPUCCIN_LATTE: Colors = Colors {
    is_dark: false,
    background: hex(0xeff1f5),
    field: hex(0xdce0e8),
    placeholder: hex(0xdce0e8),
    button: hex(0xccd0da),
    slider: hex(0xbcc0cc),
    hovered: hex(0xdce0e8),
    selected: hex(0xccd0da),
    line: hex(0xbcc0cc),
    text: hex(0x5c5f77),
    weak: hex(0x63667c),
    button_text: hex(0x4c4f69),
    strong: hex(0x25273a),
    accent: hex(0x8839ef),
    chosen: hex(0xd9c8fb),
    chosen_text: hex(0x4c1d95),
    problem: hex(0xa34700),
};

/// From <https://draculatheme.com/contribute>.
pub const DRACULA: Colors = Colors {
    is_dark: true,
    background: hex(0x282a36),
    field: hex(0x191a21),
    placeholder: hex(0x343746),
    button: hex(0x44475a),
    slider: hex(0x565a73),
    hovered: hex(0x44475a),
    selected: hex(0x343746),
    line: hex(0x44475a),
    text: hex(0xc8c8d6),
    weak: hex(0xa2a9c6),
    button_text: hex(0xe0e0de),
    strong: hex(0xf8f8f2),
    accent: hex(0xbd93f9),
    chosen: hex(0x554878),
    chosen_text: hex(0xf8f8f2),
    problem: hex(0xffb86c),
};

/// From <https://github.com/morhetz/gruvbox>.
pub const GRUVBOX: Colors = Colors {
    is_dark: true,
    background: hex(0x282828),
    field: hex(0x1d2021),
    placeholder: hex(0x32302f),
    button: hex(0x3c3836),
    slider: hex(0x504945),
    hovered: hex(0x504945),
    selected: hex(0x3c3836),
    line: hex(0x504945),
    text: hex(0xd5c4a1),
    weak: hex(0xa89984),
    button_text: hex(0xebdbb2),
    strong: hex(0xfbf1c7),
    accent: hex(0xfabd2f),
    chosen: hex(0x685424),
    chosen_text: hex(0xfbf1c7),
    problem: hex(0xfe8019),
};

/// From <https://www.nordtheme.com/docs/colors-and-palettes>.
pub const NORD: Colors = Colors {
    is_dark: true,
    background: hex(0x2e3440),
    field: hex(0x242933),
    placeholder: hex(0x3b4252),
    button: hex(0x434c5e),
    slider: hex(0x4c566a),
    hovered: hex(0x434c5e),
    selected: hex(0x3b4252),
    line: hex(0x4c566a),
    text: hex(0xc8cfdb),
    weak: hex(0xa5aebf),
    button_text: hex(0xd8dee9),
    strong: hex(0xeceff4),
    accent: hex(0x88c0d0),
    chosen: hex(0x465e7e),
    chosen_text: hex(0xeceff4),
    problem: hex(0xebcb8b),
};

/// From <https://rosepinetheme.com/palette>.
pub const ROSE_PINE: Colors = Colors {
    is_dark: true,
    background: hex(0x191724),
    field: hex(0x12101b),
    placeholder: hex(0x1f1d2e),
    button: hex(0x26233a),
    slider: hex(0x403d52),
    hovered: hex(0x403d52),
    selected: hex(0x26233a),
    line: hex(0x403d52),
    text: hex(0xbebbd4),
    weak: hex(0x9a96b4),
    button_text: hex(0xd6d3ea),
    strong: hex(0xe0def4),
    accent: hex(0xebbcba),
    chosen: hex(0x52405a),
    chosen_text: hex(0xe0def4),
    problem: hex(0xf6c177),
};

/// From <https://github.com/folke/tokyonight.nvim>.
pub const TOKYO_NIGHT: Colors = Colors {
    is_dark: true,
    background: hex(0x1a1b26),
    field: hex(0x121219),
    placeholder: hex(0x24283b),
    button: hex(0x2f334d),
    slider: hex(0x414868),
    hovered: hex(0x3b4261),
    selected: hex(0x292e42),
    line: hex(0x3b4261),
    text: hex(0xa9b1d6),
    weak: hex(0x8c94b8),
    button_text: hex(0xb4bde8),
    strong: hex(0xc0caf5),
    accent: hex(0x7aa2f7),
    chosen: hex(0x314782),
    chosen_text: hex(0xc0caf5),
    problem: hex(0xff9e64),
};

const fn hex(color: u32) -> Color32 {
    let [_, red, green, blue] = color.to_be_bytes();
    Color32::from_rgb(red, green, blue)
}
