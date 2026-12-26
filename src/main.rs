mod apps;
mod config;
mod draw;
mod grid;
mod hyprland;
mod listen;
mod overlay;
mod phrases;
mod pointer;

use std::{env, error::Error, path::PathBuf, process::ExitCode};

use apps::{App, SpokenName};
use grid::GridCommand;
use listen::{Heard, Listener, record_microphone};
use overlay::Overlay;
use phrases::Lexicon;

/// `Open` and `GoTo` hold the index of the app.
enum Command {
    Open(usize),
    GoTo(usize),
    CloseWindow,
    GoToWorkspace(usize),
    Grid(GridCommand),
}

impl Command {
    fn run(&self, apps: &[App], grid: &mut Option<Overlay>) {
        let (action, result) = match *self {
            Self::Open(app) => (
                format!("open {}", apps[app].name),
                apps[app].launch().map_err(|e| e.to_string()),
            ),
            Self::GoTo(app) => (
                format!("go to {}", apps[app].name),
                hyprland::go_to_window(&apps[app].window_classes),
            ),
            Self::CloseWindow => ("close window".to_owned(), hyprland::close_window()),
            Self::GoToWorkspace(number) => (
                format!("go to workspace {number}"),
                hyprland::go_to_workspace(number),
            ),
            Self::Grid(command) => (
                match command {
                    GridCommand::Open => "open the grid".to_owned(),
                    GridCommand::Zoom(number) => format!("zoom in on {number}"),
                    GridCommand::Back => "go back in the grid".to_owned(),
                    GridCommand::Click => "click".to_owned(),
                    GridCommand::Cancel => "close the grid".to_owned(),
                },
                overlay::run(grid, command),
            ),
        };
        match result {
            Ok(()) => println!("{action}"),
            Err(e) => eprintln!("Could not {action}: {e}"),
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("handsoff: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let model_dir = PathBuf::from(
        env::var_os("HANDSOFF_MODEL_DIR")
            .ok_or("HANDSOFF_MODEL_DIR is not set, use `nix develop`")?,
    );
    let lexicon = Lexicon::load(&model_dir)?;
    let apps = apps::installed();
    let aliases = config::load("aliases", apps::parse_aliases)?;
    let names = apps::spoken_names(&apps, &aliases, &lexicon);
    let wake_phrase = config::load("wake-phrase", |text| {
        phrases::parse_wake_phrase(text, &lexicon)
    })?;
    let alias_problems = apps::alias_problems(&apps, &aliases, &lexicon);
    print_overview(&wake_phrase, &apps, &names, &alias_problems);

    let (phrases, commands): (Vec<_>, Vec<_>) = commands(&wake_phrase, &names, &lexicon)?
        .into_iter()
        .unzip();
    let listener = Listener::new(&model_dir, &lexicon, &wake_phrase, &phrases)?;
    let mut recorder = record_microphone()?;
    let audio = recorder.stdout.take().ok_or("pw-record has no output")?;
    println!("\nListening. Press Ctrl+C to stop.");
    let mut grid = None;
    listener.run(audio, |heard| match heard {
        Heard::Phrase(index) => commands[index].run(&apps, &mut grid),
        Heard::Workspace(number) => Command::GoToWorkspace(number).run(&apps, &mut grid),
        Heard::Grid(command) => Command::Grid(command).run(&apps, &mut grid),
    })?;

    Err(format!(
        "the microphone stopped: pw-record ended with {}",
        recorder.wait()?
    )
    .into())
}

/// Returns the sounds of each command, except for workspaces, which the listener handles.
fn commands(
    wake_phrase: &str,
    names: &[SpokenName],
    lexicon: &Lexicon,
) -> Result<Vec<(String, Command)>, String> {
    let sounds = |words: &str| lexicon.command_sounds(&format!("{wake_phrase} {words}"));
    let mut commands = vec![(sounds("close window")?, Command::CloseWindow)];
    let (open, go_to) = (sounds("open")?, sounds("go to")?);
    for name in names {
        commands.push((format!("{open} {}", name.sounds), Command::Open(name.app)));
        commands.push((format!("{go_to} {}", name.sounds), Command::GoTo(name.app)));
    }
    Ok(commands)
}

fn print_overview(
    wake_phrase: &str,
    apps: &[App],
    names: &[SpokenName],
    alias_problems: &[String],
) {
    println!("Say \"{wake_phrase}\" and then:");
    println!(
        "  close window\n  workspace one ... workspace ten\n  open ... / go to ...\n  grid (then a number, click, back or cancel)"
    );
    println!("\nApps:");
    let mut unnamed = Vec::new();
    let mut unsupported = Vec::new();
    for (index, app) in apps.iter().enumerate() {
        let spoken: Vec<&str> = names
            .iter()
            .filter(|name| name.app == index)
            .map(|name| name.text.as_str())
            .collect();
        if app.needs_terminal {
            unsupported.push(app.name.as_str());
        } else if spoken.is_empty() {
            unnamed.push(format!("  {} (app id: {})", app.name, app.id));
        } else {
            println!("  {}", spoken.join(" / "));
        }
    }
    if !unnamed.is_empty()
        && let Some(path) = config::path("aliases")
    {
        println!(
            "\nNot in the English dictionary:\n{}\nTo use them, add words that sound alike to {}, like `row fee = rofi`.",
            unnamed.join("\n"),
            path.display()
        );
    }
    if !alias_problems.is_empty() {
        println!(
            "\nAliases that don't work:\n  {}",
            alias_problems.join("\n  ")
        );
    }
    if !unsupported.is_empty() {
        println!(
            "\nTerminal apps can't be opened yet: {}",
            unsupported.join(", ")
        );
    }
}
