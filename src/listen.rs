use std::{
    collections::VecDeque,
    error::Error,
    io::{self, Read},
    path::Path,
    process::{Child, Command, Stdio},
};

use sherpa_onnx::{KeywordSpotter, KeywordSpotterConfig, OnlineStream};

use crate::{
    grid::GridCommand,
    phrases::{GRID_WORDS, Lexicon, WORKSPACES},
};

const SAMPLE_RATE: i32 = 16_000;
const CHUNK_BYTES: usize = 3_200; // 100 ms of 16-bit mono
const REPLAYED_CHUNKS: usize = 25;
const CHUNKS_TO_SAY_NUMBER: usize = 20;
const CHUNKS_UNTIL_GRID_CLOSES: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    /// The index of the phrase.
    Phrase(usize),
    /// The number of the workspace.
    Workspace(usize),
    /// Also closes the grid after a while without commands, or when another command is heard.
    Grid(GridCommand),
}

/// After a start as long as "hey linux workspace", short numbers win over the right one.
/// So that start is one phrase, and the number is then recognized without the wake phrase.
pub struct Listener {
    phrases: KeywordSpotter,
    workspace_start: usize,
    grid_start: usize,
    workspaces: KeywordSpotter,
    grid: KeywordSpotter,
}

impl Listener {
    /// Takes phrases as sounds, see [`Lexicon::sounds`]. Workspace and grid commands are always included.
    pub fn new(
        model_dir: &Path,
        lexicon: &Lexicon,
        wake_phrase: &str,
        phrases: &[String],
    ) -> Result<Self, Box<dyn Error>> {
        let workspace_start = phrases.len();
        let grid_start = workspace_start + 1;
        let mut phrases = phrases.to_vec();
        phrases.push(lexicon.command_sounds(&format!("{wake_phrase} workspace"))?);
        phrases.push(lexicon.command_sounds(&format!("{wake_phrase} grid"))?);
        let workspaces = WORKSPACES
            .iter()
            .map(|number| lexicon.command_sounds(&format!("workspace {number}")))
            .collect::<Result<Vec<_>, _>>()?;
        // "grid" itself is included to find out where it ends
        let grid = GRID_WORDS
            .iter()
            .map(|(word, _)| *word)
            .chain(["grid"])
            .map(|word| lexicon.command_sounds(word))
            .collect::<Result<Vec<_>, _>>()?;

        let config = KeywordSpotterConfig {
            // At the default of 1.0, clearly spoken commands are often missed
            keywords_score: 2.0,
            // The default of 4 loses commands early on, because they all start with the same words
            max_active_paths: 32,
            ..Default::default()
        };
        let phrases = create_spotter(config, model_dir, &phrases)?;

        let config = KeywordSpotterConfig {
            max_active_paths: 16,
            // At the default of 1, "ten" is cut short and heard as "two"
            num_trailing_blanks: 3,
            ..Default::default()
        };
        let workspaces = create_spotter(config.clone(), model_dir, &workspaces)?;
        let config = KeywordSpotterConfig {
            // Single words score lower than whole commands
            keywords_threshold: 0.1,
            // Otherwise the first of two quick words is lost
            num_trailing_blanks: 1,
            ..config
        };
        let grid = create_spotter(config, model_dir, &grid)?;

        Ok(Self {
            phrases,
            workspace_start,
            grid_start,
            workspaces,
            grid,
        })
    }

    /// Calls `heard` for each recognized command until the audio ends.
    pub fn run(&self, mut audio: impl Read, mut heard: impl FnMut(Heard)) -> io::Result<()> {
        let stream = self.phrases.create_stream();
        let mut recent = VecDeque::with_capacity(REPLAYED_CHUNKS);
        let mut number: Option<(OnlineStream, usize)> = None;
        let mut grid: Option<(OnlineStream, usize, bool)> = None;
        let mut chunk = [0; CHUNK_BYTES];
        loop {
            match audio.read_exact(&mut chunk) {
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                result => result?,
            }
            let samples: Vec<f32> = chunk
                .as_chunks()
                .0
                .iter()
                .map(|&sample| f32::from(i16::from_le_bytes(sample)) / 32_768.0)
                .collect();

            if let Some((stream, chunks_left)) = &mut number {
                stream.accept_waveform(SAMPLE_RATE, &samples);
                *chunks_left -= 1;
                if let Some(index) = next_phrase(&self.workspaces, stream) {
                    heard(Heard::Workspace(index + 1));
                    number = None;
                } else if *chunks_left == 0 {
                    number = None;
                }
            }

            if let Some((stream, chunks_left, started)) = &mut grid {
                stream.accept_waveform(SAMPLE_RATE, &samples);
                *chunks_left -= 1;
                let mut closed = false;
                // No reset after a word, because that loses the next one when it follows quickly
                while !closed && let Some(index) = next_phrase(&self.grid, stream) {
                    let Some(&(_, command)) = GRID_WORDS.get(index) else {
                        *started = true;
                        continue;
                    };
                    if !*started {
                        continue;
                    }
                    heard(Heard::Grid(command));
                    *chunks_left = CHUNKS_UNTIL_GRID_CLOSES;
                    closed = matches!(command, GridCommand::Click | GridCommand::Cancel);
                }
                *started = true;
                if *chunks_left == 0 {
                    heard(Heard::Grid(GridCommand::Cancel));
                    closed = true;
                }
                if closed {
                    grid = None;
                }
            }

            stream.accept_waveform(SAMPLE_RATE, &samples);
            if recent.len() == REPLAYED_CHUNKS {
                recent.pop_front();
            }
            recent.push_back(samples);
            while let Some(index) = next_phrase(&self.phrases, &stream) {
                self.phrases.reset(&stream);
                if index == self.grid_start {
                    heard(Heard::Grid(GridCommand::Open));
                    // The first number is often said before "grid" is recognized
                    let stream = self.grid.create_stream();
                    for samples in &recent {
                        stream.accept_waveform(SAMPLE_RATE, samples);
                    }
                    grid = Some((stream, CHUNKS_UNTIL_GRID_CLOSES, false));
                    continue;
                }
                if grid.take().is_some() {
                    heard(Heard::Grid(GridCommand::Cancel));
                }
                if index == self.workspace_start {
                    let stream = self.workspaces.create_stream();
                    for samples in &recent {
                        stream.accept_waveform(SAMPLE_RATE, samples);
                    }
                    number = Some((stream, CHUNKS_TO_SAY_NUMBER));
                } else {
                    heard(Heard::Phrase(index));
                }
            }
        }
    }
}

fn create_spotter(
    mut config: KeywordSpotterConfig,
    model_dir: &Path,
    phrases: &[String],
) -> Result<KeywordSpotter, &'static str> {
    let file = |name: &str| Some(model_dir.join(name).to_string_lossy().into_owned());
    let model = &mut config.model_config;
    model.transducer.encoder = file("encoder-epoch-13-avg-2-chunk-16-left-64.int8.onnx");
    model.transducer.decoder = file("decoder-epoch-13-avg-2-chunk-16-left-64.onnx");
    model.transducer.joiner = file("joiner-epoch-13-avg-2-chunk-16-left-64.int8.onnx");
    model.tokens = file("tokens.txt");
    model.num_threads = 1;
    config.keywords_buf = Some(
        phrases
            .iter()
            .enumerate()
            .map(|(index, sounds)| format!("{sounds} @{index}\n"))
            .collect(),
    );
    KeywordSpotter::create(&config).ok_or("could not start the speech recognizer")
}

/// Returns the index of the next recognized phrase in the audio so far.
fn next_phrase(spotter: &KeywordSpotter, stream: &OnlineStream) -> Option<usize> {
    while spotter.is_ready(stream) {
        spotter.decode(stream);
        let result = spotter.get_result(stream);
        if let Some(index) = result.and_then(|r| r.keyword.parse().ok()) {
            return Some(index);
        }
    }
    None
}

/// Records 16 kHz mono audio from the default microphone to the child's stdout.
pub fn record_microphone() -> Result<Child, Box<dyn Error>> {
    Command::new("pw-record")
        .args(["--raw", "--rate", "16000", "--channels", "1"])
        .args(["--format", "s16", "--latency", "50ms", "-"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run pw-record (is PipeWire installed?): {e}").into())
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, env, fs, path::PathBuf, thread};

    use super::*;
    use crate::phrases::DEFAULT_WAKE_PHRASE;

    fn model_dir() -> PathBuf {
        env::var_os("HANDSOFF_MODEL_DIR").unwrap().into()
    }

    /// Returns what was heard and how many seconds after the last speech.
    fn hear(listener: &Listener, audio: &[u8]) -> Vec<(Heard, f32)> {
        const BYTES_PER_SECOND: f32 = 32_000.0;
        let loudness: Vec<f32> = audio.as_chunks().0.iter().map(loudness).collect();
        let loudest = loudness.iter().copied().fold(0.0, f32::max);
        let speech_end = loudness
            .iter()
            .rposition(|&frame| frame > 0.1 * loudest)
            .map_or(0.0, |frame| (frame + 1) as f32 * 320.0 / BYTES_PER_SECOND);

        let read = Cell::new(0);
        let silence = io::repeat(0).take(64_000);
        let counted = CountingReader(audio.chain(silence), &read);
        let mut heard = Vec::new();
        listener
            // Commands at the very start of the audio are often missed, but a microphone has always been on for longer
            .run(io::repeat(0).take(16_000).chain(counted), |command| {
                heard.push((command, read.get() as f32 / BYTES_PER_SECOND - speech_end));
            })
            .unwrap();
        heard
    }

    struct CountingReader<'a, R>(R, &'a Cell<usize>);

    impl<R: Read> Read for CountingReader<'_, R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.0.read(buf)?;
            self.1.set(self.1.get() + n);
            Ok(n)
        }
    }

    fn loudness(frame: &[u8; 320]) -> f32 {
        let power: f32 = frame
            .as_chunks()
            .0
            .iter()
            .map(|&sample| f32::from(i16::from_le_bytes(sample)).powi(2))
            .sum();
        power.sqrt()
    }

    #[test]
    fn hears_phrases_in_the_sample_audio_of_the_model() {
        let model_dir = model_dir();
        let lexicon = Lexicon::load(&model_dir).unwrap();
        let phrases = ["light up", "lovely child"].map(|p| lexicon.sounds(p).unwrap());
        let listener = Listener::new(&model_dir, &lexicon, DEFAULT_WAKE_PHRASE, &phrases).unwrap();

        for (file, expected) in [("en_0.wav", 0), ("en_1.wav", 1)] {
            let audio = fs::read(model_dir.join("test_wavs").join(file)).unwrap();
            let heard: Vec<Heard> = hear(&listener, &audio).iter().map(|h| h.0).collect();
            assert_eq!(heard, [Heard::Phrase(expected)], "{file}");
        }
    }

    /// Expects `recordings/commands/<command>-<take>.raw` and `recordings/other/*.raw`,
    /// recorded with the same options as [`record_microphone`].
    #[test]
    #[ignore = "needs your own recordings"]
    fn recognizes_recordings() {
        const PART_BYTES: usize = 150 * 32_000; // 150 seconds
        let raw_files = |dir: &str| -> Vec<PathBuf> {
            let mut files: Vec<_> = fs::read_dir(dir)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "raw"))
                .collect();
            files.sort();
            files
        };
        let command_of = |path: &Path| -> String {
            let stem = path.file_stem().unwrap().to_str().unwrap();
            stem.rsplit_once('-').unwrap().0.to_owned()
        };

        let recordings = raw_files("recordings/commands");
        let mut commands: Vec<String> = recordings.iter().map(|path| command_of(path)).collect();
        commands.dedup();
        commands.retain(|command| {
            !command.starts_with("workspace ") && command.split(' ').next() != Some("grid")
        });
        let model_dir = model_dir();
        let lexicon = Lexicon::load(&model_dir).unwrap();
        let phrases: Vec<String> = commands
            .iter()
            .map(|command| {
                lexicon
                    .sounds(&format!("{DEFAULT_WAKE_PHRASE} {command}"))
                    .unwrap()
            })
            .collect();
        let listener = Listener::new(&model_dir, &lexicon, DEFAULT_WAKE_PHRASE, &phrases).unwrap();
        let name = |heard: Heard| match heard {
            Heard::Phrase(index) => commands[index].clone(),
            Heard::Workspace(number) => format!("workspace {}", WORKSPACES[number - 1]),
            Heard::Grid(GridCommand::Open) => "grid".to_owned(),
            Heard::Grid(command) => {
                let word = GRID_WORDS.iter().find(|(_, c)| *c == command);
                word.unwrap().0.to_owned()
            }
        };
        let score = |path: &PathBuf| {
            let heard = hear(&listener, &fs::read(path).unwrap());
            let expected = command_of(path);
            let names: Vec<String> = heard.iter().map(|&(command, _)| name(command)).collect();
            let ok = names.join(" ") == expected;
            let heard: Vec<String> = heard
                .iter()
                .map(|&(command, delay)| format!("{} after {delay:.2} s", name(command)))
                .collect();
            println!("{} {expected}: {heard:?}", if ok { "ok  " } else { "MISS" });
            ok
        };

        let (right, false_triggers) = thread::scope(|scope| {
            let mut other = Vec::new();
            for path in raw_files("recordings/other") {
                for (part, audio) in fs::read(&path).unwrap().chunks(PART_BYTES).enumerate() {
                    let (listener, path, audio) = (&listener, path.clone(), audio.to_vec());
                    other.push(scope.spawn(move || {
                        let triggers = hear(listener, &audio).len();
                        println!("{} part {part}: {triggers} triggers", path.display());
                        triggers
                    }));
                }
            }
            let scores: Vec<_> = recordings
                .chunks(recordings.len().div_ceil(4))
                .map(|part| scope.spawn(|| part.iter().filter(|path| score(path)).count()))
                .collect();
            let right: usize = scores.into_iter().map(|s| s.join().unwrap()).sum();
            let false_triggers: usize = other.into_iter().map(|t| t.join().unwrap()).sum();
            (right, false_triggers)
        });

        println!(
            "{right}/{} right, {false_triggers} false triggers",
            recordings.len()
        );
        assert!(right * 10 >= recordings.len() * 9);
        assert_eq!(false_triggers, 0);
    }
}
