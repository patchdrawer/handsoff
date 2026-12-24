mod apps;
mod listen;
mod phrases;

use std::{env, error::Error, path::PathBuf, process::ExitCode};

use apps::{App, SpokenName};
use listen::{Listener, record_microphone};
use phrases::{Lexicon, OPEN_COMMAND};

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

    let open_command = lexicon
        .sounds(OPEN_COMMAND)
        .ok_or("the dictionary lacks the words of the open command")?;
    let phrases: Vec<String> = names
        .iter()
        .map(|name| format!("{open_command} {}", name.sounds))
        .collect();
    if phrases.is_empty() {
        return Err("found no apps that can be opened by voice".into());
    }

    let listener = Listener::new(&model_dir, &phrases)?;
    let mut recorder = record_microphone()?;
    let audio = recorder.stdout.take().ok_or("pw-record has no output")?;
    println!("\nListening. Press Ctrl+C to stop.");
    listener.run(audio, |index| {
        let app = &apps[names[index].app];
        println!("Opening {}", app.name);
        if let Err(e) = app.launch() {
            eprintln!("Could not open {}: {e}", app.name);
        }
    })?;

    Err(format!(
        "the microphone stopped: pw-record ended with {}",
        recorder.wait()?
    )
    .into())
}

fn print_overview(apps: &[App], names: &[SpokenName]) {
    println!("Say \"Hey Linux, open ...\"");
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
