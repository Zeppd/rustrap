use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use corestrap_downloader::{md5_bytes, md5_file};

use crate::assets;
use crate::paths::AppPaths;

const OLD_AVATAR_BG_REL: &str = "ExtraContent/places/Mobile.rbxl";

const CURSOR_FILES_2006: &[(&str, &[u8])] = &[
    (
        "content/textures/Cursors/KeyboardMouse/ArrowCursor.png",
        assets::MOD_CURSOR_2006_ARROW,
    ),
    (
        "content/textures/Cursors/KeyboardMouse/ArrowFarCursor.png",
        assets::MOD_CURSOR_2006_ARROW_FAR,
    ),
];

const CURSOR_FILES_2013: &[(&str, &[u8])] = &[
    (
        "content/textures/Cursors/KeyboardMouse/ArrowCursor.png",
        assets::MOD_CURSOR_2013_ARROW,
    ),
    (
        "content/textures/Cursors/KeyboardMouse/ArrowFarCursor.png",
        assets::MOD_CURSOR_2013_ARROW_FAR,
    ),
];

const OLD_CHARACTER_SOUNDS: &[(&str, &[u8])] = &[
    (
        "content/sounds/action_footsteps_plastic.mp3",
        assets::MOD_SOUND_OLD_WALK,
    ),
    ("content/sounds/action_jump.mp3", assets::MOD_SOUND_OLD_JUMP),
    (
        "content/sounds/action_get_up.mp3",
        assets::MOD_SOUND_OLD_GET_UP,
    ),
    ("content/sounds/action_falling.mp3", assets::MOD_SOUND_EMPTY),
    (
        "content/sounds/action_jump_land.mp3",
        assets::MOD_SOUND_EMPTY,
    ),
    ("content/sounds/action_swim.mp3", assets::MOD_SOUND_EMPTY),
    ("content/sounds/impact_water.mp3", assets::MOD_SOUND_EMPTY),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorPreset {
    #[default]
    Default,
    From2006,
    From2013,
}

impl CursorPreset {
    pub const ALL: [CursorPreset; 3] = [
        CursorPreset::Default,
        CursorPreset::From2013,
        CursorPreset::From2006,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CursorPreset::Default => "Default",
            CursorPreset::From2013 => "2013",
            CursorPreset::From2006 => "2006",
        }
    }

    fn files(self) -> &'static [(&'static str, &'static [u8])] {
        match self {
            CursorPreset::Default => &[],
            CursorPreset::From2006 => CURSOR_FILES_2006,
            CursorPreset::From2013 => CURSOR_FILES_2013,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmojiPreset {
    #[default]
    Default,
    Catmoji,
    Windows11,
    Windows10,
    Windows8,
}

impl EmojiPreset {
    pub const ALL: [EmojiPreset; 5] = [
        EmojiPreset::Default,
        EmojiPreset::Catmoji,
        EmojiPreset::Windows11,
        EmojiPreset::Windows10,
        EmojiPreset::Windows8,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EmojiPreset::Default => "Default",
            EmojiPreset::Catmoji => "Catmoji",
            EmojiPreset::Windows11 => "Windows 11",
            EmojiPreset::Windows10 => "Windows 10",
            EmojiPreset::Windows8 => "Windows 8",
        }
    }

    pub fn filename(self) -> Option<&'static str> {
        match self {
            EmojiPreset::Default => None,
            EmojiPreset::Catmoji => Some("Catmoji.ttf"),
            EmojiPreset::Windows11 => Some("Win1122H2SegoeUIEmoji.ttf"),
            EmojiPreset::Windows10 => Some("Win10April2018SegoeUIEmoji.ttf"),
            EmojiPreset::Windows8 => Some("Win8.1SegoeUIEmoji.ttf"),
        }
    }

    pub fn expected_md5(self) -> Option<&'static str> {
        match self {
            EmojiPreset::Default => None,
            EmojiPreset::Catmoji => Some("98138f398a8cde897074dd2b8d53eca0"),
            EmojiPreset::Windows11 => Some("d50758427673578ddf6c9edcdbf367f5"),
            EmojiPreset::Windows10 => Some("d8a7eecbebf9dfdf622db8ccda63aff5"),
            EmojiPreset::Windows8 => Some("2b01c6caabbe95afc92aa63b9bf100f3"),
        }
    }

    pub fn download_url(self) -> Option<String> {
        self.filename().map(|file| {
            format!(
                "https://github.com/selvoxel/rbxcustom-fontemojis/releases/download/my-phone-is-78-percent/{file}"
            )
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModsState {
    pub cursor: CursorPreset,
    pub original_cursor: CursorPreset,
    pub old_avatar_bg: bool,
    pub original_old_avatar_bg: bool,
    pub old_character_sounds: bool,
    pub original_old_character_sounds: bool,
    pub emoji: EmojiPreset,
    pub original_emoji: EmojiPreset,
    pub custom_font_source: Option<String>,
    pub original_custom_font_source: Option<String>,
}

impl ModsState {
    pub fn detect(paths: &AppPaths) -> Self {
        let mods_dir = &paths.modifications;

        let cursor = if matches_all_files(mods_dir, CURSOR_FILES_2006) {
            CursorPreset::From2006
        } else if matches_all_files(mods_dir, CURSOR_FILES_2013) {
            CursorPreset::From2013
        } else {
            CursorPreset::Default
        };

        let old_avatar_bg = file_matches_bytes(&mods_dir.join(OLD_AVATAR_BG_REL), assets::MOD_OLD_AVATAR_BG);
        let old_character_sounds = matches_any_file(mods_dir, OLD_CHARACTER_SOUNDS);

        let emoji_path = paths.emoji_font_file();
        let emoji = if emoji_path.is_file() {
            match md5_file(&emoji_path) {
                Ok(hash) => EmojiPreset::ALL
                    .into_iter()
                    .find(|p| p.expected_md5() == Some(hash.as_str()))
                    .unwrap_or(EmojiPreset::Default),
                Err(_) => EmojiPreset::Default,
            }
        } else {
            EmojiPreset::Default
        };

        let custom_font_file = paths.custom_font_file();
        let custom_font_source = if custom_font_file.is_file() {
            Some(custom_font_file.to_string_lossy().into_owned())
        } else {
            None
        };

        Self {
            cursor,
            original_cursor: cursor,
            old_avatar_bg,
            original_old_avatar_bg: old_avatar_bg,
            old_character_sounds,
            original_old_character_sounds: old_character_sounds,
            emoji,
            original_emoji: emoji,
            custom_font_source: custom_font_source.clone(),
            original_custom_font_source: custom_font_source,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.cursor != self.original_cursor
            || self.old_avatar_bg != self.original_old_avatar_bg
            || self.old_character_sounds != self.original_old_character_sounds
            || self.emoji != self.original_emoji
            || self.custom_font_source != self.original_custom_font_source
    }

    /// Applies local mod changes immediately. Returns `Ok(Some(preset))` if a non-default
    /// emoji TTF needs to be downloaded asynchronously from GitHub.
    pub fn apply_local(&mut self, paths: &AppPaths) -> Result<Option<EmojiPreset>, String> {
        let mods_dir = &paths.modifications;

        // 1. Cursor preset
        if self.cursor != self.original_cursor {
            match self.cursor {
                CursorPreset::Default => {
                    for (rel, bytes) in self.original_cursor.files() {
                        remove_if_hash_matches(&mods_dir.join(rel), bytes)?;
                    }
                }
                target => {
                    for (rel, bytes) in target.files() {
                        write_mod_file(&mods_dir.join(rel), bytes)?;
                    }
                }
            }
            self.original_cursor = self.cursor;
        }

        // 2. Old avatar background
        if self.old_avatar_bg != self.original_old_avatar_bg {
            let target = mods_dir.join(OLD_AVATAR_BG_REL);
            if self.old_avatar_bg {
                write_mod_file(&target, assets::MOD_OLD_AVATAR_BG)?;
            } else {
                remove_if_hash_matches(&target, assets::MOD_OLD_AVATAR_BG)?;
            }
            self.original_old_avatar_bg = self.old_avatar_bg;
        }

        // 3. Old character sounds
        if self.old_character_sounds != self.original_old_character_sounds {
            if self.old_character_sounds {
                for (rel, bytes) in OLD_CHARACTER_SOUNDS {
                    write_mod_file(&mods_dir.join(rel), bytes)?;
                }
            } else {
                for (rel, bytes) in OLD_CHARACTER_SOUNDS {
                    remove_if_hash_matches(&mods_dir.join(rel), bytes)?;
                }
            }
            self.original_old_character_sounds = self.old_character_sounds;
        }

        // 4. Custom font
        let dest_font = paths.custom_font_file();
        if self.custom_font_source != self.original_custom_font_source {
            match self.custom_font_source.as_deref() {
                Some(src) if !src.trim().is_empty() => {
                    let src_path = Path::new(src);
                    let same_dest = src_path
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&dest_font.to_string_lossy());
                    if !same_dest {
                        validate_font_file(src_path)?;
                        if let Some(parent) = dest_font.parent() {
                            fs::create_dir_all(parent)
                                .map_err(|e| format!("Failed to create font directory: {e}"))?;
                        }
                        clear_readonly(&dest_font);
                        fs::copy(src_path, &dest_font)
                            .map_err(|e| format!("Failed to copy custom font: {e}"))?;
                    }
                    let installed = dest_font.to_string_lossy().into_owned();
                    self.custom_font_source = Some(installed.clone());
                    self.original_custom_font_source = Some(installed);
                }
                _ => {
                    if dest_font.is_file() {
                        clear_readonly(&dest_font);
                        fs::remove_file(&dest_font)
                            .map_err(|e| format!("Failed to delete custom font: {e}"))?;
                    }
                    self.custom_font_source = None;
                    self.original_custom_font_source = None;
                }
            }
        }

        // 5. Emoji font
        let emoji_path = paths.emoji_font_file();
        if self.emoji == EmojiPreset::Default {
            if self.original_emoji != EmojiPreset::Default && emoji_path.is_file() {
                let should_delete = match (md5_file(&emoji_path), self.original_emoji.expected_md5())
                {
                    (Ok(disk), Some(expected)) => disk == expected,
                    _ => true,
                };
                if should_delete {
                    clear_readonly(&emoji_path);
                    fs::remove_file(&emoji_path)
                        .map_err(|e| format!("Failed to delete emoji font: {e}"))?;
                }
            }
            self.original_emoji = EmojiPreset::Default;
            Ok(None)
        } else {
            let already_matches = emoji_path.is_file()
                && md5_file(&emoji_path).ok().as_deref() == self.emoji.expected_md5();
            if already_matches {
                self.original_emoji = self.emoji;
                Ok(None)
            } else {
                Ok(Some(self.emoji))
            }
        }
    }
}

pub fn validate_font_file(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("Font file not found: {}", path.display()));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
        return Err("Font file must have extension .ttf, .otf, or .ttc.".into());
    }

    let mut file = File::open(path).map_err(|e| format!("Failed to read font file: {e}"))?;
    let mut header = [0u8; 4];
    file.read_exact(&mut header)
        .map_err(|_| "Font file is too small or unreadable.".to_string())?;

    const VALID_HEADERS: &[[u8; 4]] = &[
        [0x00, 0x01, 0x00, 0x00], // TTF
        [0x4F, 0x54, 0x54, 0x4F], // OTF ('OTTO')
        [0x74, 0x74, 0x63, 0x66], // TTC ('ttcf')
    ];

    if !VALID_HEADERS.contains(&header) {
        return Err("Invalid font header (expected TTF, OTF, or TTC).".into());
    }

    Ok(())
}

pub async fn download_emoji_font(
    client: &reqwest::Client,
    preset: EmojiPreset,
    dest: &Path,
) -> Result<(), String> {
    let url = preset
        .download_url()
        .ok_or_else(|| "Selected emoji preset has no download URL.".to_string())?;
    let expected_md5 = preset.expected_md5();

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed to download {}: {e}", preset.label()))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Failed to download {} (HTTP {})",
            preset.label(),
            resp.status()
        ));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read {} body: {e}", preset.label()))?;

    if let Some(expected) = expected_md5 {
        let actual = md5_bytes(&bytes);
        if actual != expected {
            return Err(format!(
                "Emoji font checksum mismatch for {} (expected {expected}, got {actual})",
                preset.label()
            ));
        }
    }

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create emoji font directory: {e}"))?;
    }

    let tmp_path = dest.with_extension("ttf.tmp");
    let write_res = (|| -> std::io::Result<()> {
        let mut f = File::create(&tmp_path)?;
        f.write_all(&bytes)?;
        f.flush()?;
        drop(f);
        clear_readonly(dest);
        fs::rename(&tmp_path, dest)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
        clear_readonly(dest);
        fs::write(dest, &bytes)
            .map_err(|e| format!("Failed to write emoji font: {e}"))?;
    }

    Ok(())
}

fn clear_readonly(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

fn write_mod_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory '{}': {e}", parent.display()))?;
    }
    clear_readonly(path);
    fs::write(path, bytes)
        .map_err(|e| format!("Failed to write mod file '{}': {e}", path.display()))
}

fn remove_if_hash_matches(path: &Path, expected_bytes: &[u8]) -> Result<(), String> {
    if !path.is_file() {
        return Ok(());
    }
    if file_matches_bytes(path, expected_bytes) {
        clear_readonly(path);
        fs::remove_file(path)
            .map_err(|e| format!("Failed to delete mod file '{}': {e}", path.display()))?;
    }
    Ok(())
}

fn file_matches_bytes(path: &Path, expected_bytes: &[u8]) -> bool {
    if !path.is_file() {
        return false;
    }
    md5_file(path)
        .map(|disk| disk == md5_bytes(expected_bytes))
        .unwrap_or(false)
}

fn matches_all_files(base: &Path, files: &[(&str, &[u8])]) -> bool {
    !files.is_empty() && files.iter().all(|(rel, bytes)| file_matches_bytes(&base.join(rel), bytes))
}

fn matches_any_file(base: &Path, files: &[(&str, &[u8])]) -> bool {
    files.iter().any(|(rel, bytes)| file_matches_bytes(&base.join(rel), bytes))
}
