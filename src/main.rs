mod listen;
mod phrases;

use std::{env, error::Error, path::PathBuf, process::ExitCode};

use listen::{Listener, record_microphone};
use phrases::Lexicon;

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

    let names: Vec<String> = env::args().skip(1).collect();
    if names.is_empty() {
        return Err("usage: handsoff <app name>...".into());
    }
    let phrases = names
        .iter()
        .map(|name| {
            lexicon
                .sounds(&format!("linux open {name}"))
                .ok_or_else(|| format!("\"{name}\" has a word that is not in the dictionary"))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let listener = Listener::new(&model_dir, &phrases)?;
    let mut recorder = record_microphone()?;
    let audio = recorder.stdout.take().ok_or("pw-record has no output")?;
    println!("Listening. Say \"Linux, open {}\".", names.join(" / "));
    listener.run(audio, |index| println!("Heard: {}", names[index]))?;

    Err(format!(
        "the microphone stopped: pw-record ended with {}",
        recorder.wait()?
    )
    .into())
}
