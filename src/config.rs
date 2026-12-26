use std::{env, fs, io::ErrorKind, path::PathBuf};

pub fn path(file: &str) -> Option<PathBuf> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".config")))?;
    Some(config.join("handsoff").join(file))
}

/// Parses a config file, or empty text if it doesn't exist. Errors name the file.
pub fn load<T>(file: &str, parse: impl Fn(&str) -> Result<T, String>) -> Result<T, String> {
    let Some(path) = path(file) else {
        return parse("");
    };
    let text = match fs::read_to_string(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        result => result.map_err(|e| format!("could not read {}: {e}", path.display()))?,
    };
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Skips empty lines and comments.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}
