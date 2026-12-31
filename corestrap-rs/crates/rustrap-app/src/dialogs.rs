use std::path::PathBuf;

#[cfg(windows)]
pub fn pick_open_file(title: &str, filter_name: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter(filter_name, extensions)
        .pick_file()
}

#[cfg(not(windows))]
pub fn pick_open_file(_title: &str, _filter_name: &str, _extensions: &[&str]) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub fn pick_save_file(
    title: &str,
    default_name: &str,
    filter_name: &str,
    extensions: &[&str],
) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .set_file_name(default_name)
        .add_filter(filter_name, extensions)
        .save_file()
}

#[cfg(not(windows))]
pub fn pick_save_file(
    _title: &str,
    _default_name: &str,
    _filter_name: &str,
    _extensions: &[&str],
) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}

#[cfg(not(windows))]
pub fn pick_folder(_title: &str) -> Option<PathBuf> {
    None
}

pub fn native_dialogs_available() -> bool {
    cfg!(windows)
}
