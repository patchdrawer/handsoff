mod apps;
mod hyprland;
mod listen;
mod phrases;

use std::{env, error::Error, path::PathBuf, process::ExitCode};

use apps::{App, SpokenName};
use listen::{Listener, record_microphone};
use phrases::{Lexicon, WAKE_PHRASE};

const WORKSPACES: [&str; 10] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];

/// `Open` and `GoTo` hold the index of the app.
enum Command {
    Open(usize),
    GoTo(usize),
    CloseWindow,
    GoToWorkspace(usize),
}

impl Command {
    fn run(&self, apps: &[App]) {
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
    let names = apps::spoken_names(&apps, &apps::load_aliases()?, &lexicon);
    print_overview(&apps, &names);

    let (phrases, commands): (Vec<_>, Vec<_>) = commands(&names, &lexicon)?.into_iter().unzip();
    let listener = Listener::new(&model_dir, &phrases)?;
    let mut recorder = record_microphone()?;
    let audio = recorder.stdout.take().ok_or("pw-record has no output")?;
    println!("\nListening. Press Ctrl+C to stop.");
    listener.run(audio, |index| commands[index].run(&apps))?;

    Err(format!(
        "the microphone stopped: pw-record ended with {}",
        recorder.wait()?
    )
    .into())
}

/// Returns the sounds of each command.
fn commands(names: &[SpokenName], lexicon: &Lexicon) -> Result<Vec<(String, Command)>, String> {
    let sounds = |words: &str| {
        lexicon
            .sounds(&format!("{WAKE_PHRASE} {words}"))
            .ok_or_else(|| format!("the dictionary lacks a word of \"{WAKE_PHRASE} {words}\""))
    };
    let mut commands = vec![(sounds("close window")?, Command::CloseWindow)];
    for (index, number) in WORKSPACES.iter().enumerate() {
        let phrase = sounds(&format!("workspace {number}"))?;
        commands.push((phrase, Command::GoToWorkspace(index + 1)));
    }
    let (open, go_to) = (sounds("open")?, sounds("go to")?);
    for name in names {
        commands.push((format!("{open} {}", name.sounds), Command::Open(name.app)));
        commands.push((format!("{go_to} {}", name.sounds), Command::GoTo(name.app)));
    }
    Ok(commands)
}

fn print_overview(apps: &[App], names: &[SpokenName]) {
    println!("Say \"Hey Linux\" and then:");
    println!("  close window\n  workspace one ... workspace ten\n  open ... / go to ...");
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
            unnamed.push(format!("  {} = {}", app.name, app.id));
        } else {
            println!("  {}", spoken.join(" / "));
        }
    }
    if !unnamed.is_empty()
        && let Some(path) = apps::aliases_path()
    {
        println!(
            "\nNo known pronunciation. Add `words that sound like it = app id` to {}:\n{}",
            path.display(),
            unnamed.join("\n")
        );
    }
    if !unsupported.is_empty() {
        println!(
            "\nTerminal apps can't be opened yet: {}",
            unsupported.join(", ")
        );
    }
}
