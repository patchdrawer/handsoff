use std::{
    collections::HashSet,
    env, fs,
    io::{self, ErrorKind},
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
};

use freedesktop_desktop_entry::{DesktopEntry, Iter, current_desktop, default_paths};

use crate::phrases::Lexicon;

pub struct App {
    pub id: String,
    pub name: String,
    pub needs_terminal: bool,
    pub window_classes: Vec<String>,
    generic_name: Option<String>,
    command: Vec<String>,
}

impl App {
    fn from_entry(entry: &DesktopEntry) -> Option<Self> {
        // Untranslated names, because the speech model only knows English
        let locales: &[&str] = &[];
        Some(Self {
            id: entry.id().to_owned(),
            name: entry.name(locales)?.into_owned(),
            needs_terminal: entry.terminal(),
            window_classes: [Some(entry.id()), entry.startup_wm_class()]
                .into_iter()
                .flatten()
                .map(str::to_owned)
                .collect(),
            generic_name: entry.generic_name(locales).map(|name| name.into_owned()),
            command: entry.parse_exec().ok()?,
        })
    }

    pub fn launch(&self) -> io::Result<()> {
        let (program, args) = self
            .command
            .split_first()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "empty launch command"))?;
        // Its own process group keeps the app open when handsoff gets Ctrl+C
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        thread::spawn(move || child.wait());
        Ok(())
    }
}

pub fn installed() -> Vec<App> {
    let desktops = current_desktop().unwrap_or_default();
    installed_in(default_paths(), &desktops)
}

fn installed_in(folders: impl Iterator<Item = PathBuf>, desktops: &[String]) -> Vec<App> {
    let on_this_desktop = |names: Vec<&str>| {
        names
            .iter()
            .any(|name| desktops.iter().any(|d| d.eq_ignore_ascii_case(name)))
    };
    let mut seen = HashSet::new();
    Iter::new(folders)
        .entries(None::<&[&str]>)
        .filter(|entry| seen.insert(entry.id().to_owned()))
        .filter(|entry| !entry.no_display() && !entry.hidden())
        .filter(|entry| entry.only_show_in().is_none_or(on_this_desktop))
        .filter(|entry| !entry.not_show_in().is_some_and(on_this_desktop))
        .filter_map(|entry| App::from_entry(&entry))
        .collect()
}

pub struct Alias {
    spoken: String,
    app_id: String,
}

pub fn aliases_path() -> Option<PathBuf> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".config")))?;
    Some(config.join("handsoff/aliases"))
}

pub fn load_aliases() -> Result<Vec<Alias>, String> {
    let Some(path) = aliases_path() else {
        return Ok(Vec::new());
    };
    match fs::read_to_string(&path) {
        Ok(text) => parse_aliases(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("could not read {}: {e}", path.display())),
    }
}

fn parse_aliases(text: &str) -> Result<Vec<Alias>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (spoken, app_id) = line
                .split_once('=')
                .ok_or_else(|| format!("expected `spoken name = app id`, got `{line}`"))?;
            Ok(Alias {
                spoken: spoken.trim().to_owned(),
                app_id: app_id.trim().trim_end_matches(".desktop").to_owned(),
            })
        })
        .collect()
}

/// Something the user can call `apps[app]`.
#[derive(Clone, Debug, PartialEq)]
pub struct SpokenName {
    pub text: String,
    pub sounds: String,
    pub app: usize,
}

/// Aliases win over names, and names over generic names like "Web Browser".
/// A name that fits several apps is left out.
pub fn spoken_names(apps: &[App], aliases: &[Alias], lexicon: &Lexicon) -> Vec<SpokenName> {
    let usable = || apps.iter().enumerate().filter(|(_, a)| !a.needs_terminal);
    let from_aliases = aliases.iter().filter_map(|alias| {
        let (app, _) = usable().find(|(_, a)| a.id == alias.app_id)?;
        Some((alias.spoken.as_str(), app))
    });
    let from_names = usable().map(|(app, a)| (a.name.as_str(), app));
    let from_generic_names =
        usable().filter_map(|(app, a)| Some((a.generic_name.as_deref()?, app)));

    let mut chosen: Vec<SpokenName> = Vec::new();
    for candidates in [
        from_aliases.collect::<Vec<_>>(),
        from_names.collect(),
        from_generic_names.collect(),
    ] {
        let new: Vec<SpokenName> = candidates
            .into_iter()
            .filter_map(|(text, app)| {
                Some(SpokenName {
                    text: text.to_owned(),
                    sounds: lexicon.sounds(text)?,
                    app,
                })
            })
            .filter(|name| chosen.iter().all(|c| c.sounds != name.sounds))
            .collect();
        let ambiguous = |name: &SpokenName| {
            new.iter()
                .any(|n| n.sounds == name.sounds && n.app != name.app)
        };
        chosen.extend(new.iter().filter(|name| !ambiguous(name)).cloned());
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str, generic_name: Option<&str>) -> App {
        App {
            id: id.to_owned(),
            name: name.to_owned(),
            needs_terminal: false,
            window_classes: Vec::new(),
            generic_name: generic_name.map(str::to_owned),
            command: vec!["true".to_owned()],
        }
    }

    fn lexicon() -> Lexicon {
        Lexicon::parse(
            "WEB W\nBROWSER B\nFOO F\nBAR R\nM M\n",
            "W 0\nB 1\nF 2\nR 3\nM 4\n",
        )
    }

    fn names(apps: &[App], aliases: &str) -> Vec<(String, usize)> {
        spoken_names(apps, &parse_aliases(aliases).unwrap(), &lexicon())
            .into_iter()
            .map(|name| (name.text, name.app))
            .collect()
    }

    #[test]
    fn uses_names_and_generic_names() {
        let apps = [
            app("foo", "Foo", Some("Web Browser")),
            app("bar", "Bar", None),
        ];
        let expected = [("Foo", 0), ("Bar", 1), ("Web Browser", 0)].map(|(n, a)| (n.to_owned(), a));
        assert_eq!(names(&apps, ""), expected);
    }

    #[test]
    fn leaves_out_generic_names_shared_by_several_apps() {
        let apps = [
            app("foo", "Foo", Some("Web Browser")),
            app("bar", "Bar", Some("web browser")),
        ];
        assert_eq!(
            names(&apps, ""),
            [("Foo".to_owned(), 0), ("Bar".to_owned(), 1)]
        );
    }

    #[test]
    fn aliases_name_apps_the_dictionary_does_not_know() {
        let apps = [app("mpv", "mpv", None)];
        assert_eq!(names(&apps, ""), []);
        assert_eq!(
            names(&apps, "# player\n\nm = mpv.desktop\n"),
            [("m".to_owned(), 0)]
        );
    }

    #[test]
    fn aliases_win_over_names() {
        let apps = [app("foo", "Foo", None), app("bar", "Bar", None)];
        assert_eq!(
            names(&apps, "foo = bar"),
            [("foo".to_owned(), 1), ("Bar".to_owned(), 1)]
        );
    }

    #[test]
    fn terminal_apps_get_no_names() {
        let mut foo = app("foo", "Foo", None);
        foo.needs_terminal = true;
        assert_eq!(names(&[foo], "bar = foo"), []);
    }

    #[test]
    fn rejects_malformed_aliases() {
        assert!(parse_aliases("foo bar").is_err());
    }

    #[test]
    fn reads_desktop_files() {
        let root = env::temp_dir().join(format!("handsoff-test-{}", std::process::id()));
        let write = |folder: &str, id: &str, body: &str| {
            fs::create_dir_all(root.join(folder)).unwrap();
            let text = format!("[Desktop Entry]\nType=Application\n{body}\n");
            fs::write(root.join(folder).join(format!("{id}.desktop")), text).unwrap();
        };
        write("user", "both", "Name=User copy\nExec=\"my app\" --new %U");
        write("system", "both", "Name=System copy\nExec=app");
        write("user", "masked", "Name=Masked\nExec=app\nNoDisplay=true");
        write("system", "masked", "Name=Masked\nExec=app");
        write(
            "system",
            "gnome",
            "Name=Gnome only\nExec=app\nOnlyShowIn=GNOME;",
        );
        write(
            "system",
            "ours",
            "Name=Ours\nExec=app\nOnlyShowIn=Hyprland;\nTerminal=true\nStartupWMClass=Our App",
        );

        let folders = ["user", "system"].map(|folder| root.join(folder));
        let apps = installed_in(folders.into_iter(), &["hyprland".to_owned()]);
        fs::remove_dir_all(&root).unwrap();

        let found: Vec<_> = apps
            .iter()
            .map(|a| (a.name.as_str(), a.needs_terminal))
            .collect();
        assert_eq!(found, [("User copy", false), ("Ours", true)]);
        assert_eq!(apps[0].command, ["my app", "--new"]);
        assert_eq!(apps[0].window_classes, ["both"]);
        assert_eq!(apps[1].window_classes, ["ours", "Our App"]);
    }
}
