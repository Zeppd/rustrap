use image::ImageFormat;

pub const RUSTRAP_LOGO_PNG: &[u8] = include_bytes!("../assets/RustrapLogo.png");

// Embedded mod preset files
pub const MOD_OLD_AVATAR_BG: &[u8] = include_bytes!("../assets/mods/OldAvatarBackground.rbxl");

pub const MOD_CURSOR_2006_ARROW: &[u8] =
    include_bytes!("../assets/mods/Cursor/From2006/ArrowCursor.png");
pub const MOD_CURSOR_2006_ARROW_FAR: &[u8] =
    include_bytes!("../assets/mods/Cursor/From2006/ArrowFarCursor.png");

pub const MOD_CURSOR_2013_ARROW: &[u8] =
    include_bytes!("../assets/mods/Cursor/From2013/ArrowCursor.png");
pub const MOD_CURSOR_2013_ARROW_FAR: &[u8] =
    include_bytes!("../assets/mods/Cursor/From2013/ArrowFarCursor.png");

pub const MOD_SOUND_OLD_WALK: &[u8] = include_bytes!("../assets/mods/Sounds/OldWalk.mp3");
pub const MOD_SOUND_OLD_JUMP: &[u8] = include_bytes!("../assets/mods/Sounds/OldJump.mp3");
pub const MOD_SOUND_OLD_GET_UP: &[u8] = include_bytes!("../assets/mods/Sounds/OldGetUp.mp3");
pub const MOD_SOUND_EMPTY: &[u8] = include_bytes!("../assets/mods/Sounds/Empty.mp3");

// All 9 shortcut / bootstrapper icons
pub const EMBEDDED_ICONS: &[(&str, &[u8])] = &[
    (
        "IconRustrap.ico",
        include_bytes!("../assets/icons/IconRustrap.ico"),
    ),
    (
        "IconBloxstrap.ico",
        include_bytes!("../assets/icons/IconBloxstrap.ico"),
    ),
    (
        "Icon2008.ico",
        include_bytes!("../assets/icons/Icon2008.ico"),
    ),
    (
        "Icon2011.ico",
        include_bytes!("../assets/icons/Icon2011.ico"),
    ),
    (
        "IconEarly2015.ico",
        include_bytes!("../assets/icons/IconEarly2015.ico"),
    ),
    (
        "IconLate2015.ico",
        include_bytes!("../assets/icons/IconLate2015.ico"),
    ),
    (
        "Icon2017.ico",
        include_bytes!("../assets/icons/Icon2017.ico"),
    ),
    (
        "Icon2019.ico",
        include_bytes!("../assets/icons/Icon2019.ico"),
    ),
    (
        "Icon2022.ico",
        include_bytes!("../assets/icons/Icon2022.ico"),
    ),
];

#[derive(Debug, Clone)]
pub struct DecodedLogo {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn decode_embedded_logo() -> Result<DecodedLogo, String> {
    let img = image::load_from_memory_with_format(RUSTRAP_LOGO_PNG, ImageFormat::Png)
        .map_err(|e| format!("Failed to decode embedded logo: {e}"))?;
    let rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(DecodedLogo {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}
