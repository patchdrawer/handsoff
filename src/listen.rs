use std::{
    error::Error,
    io::{self, Read},
    path::Path,
    process::{Child, Command, Stdio},
};

use sherpa_onnx::{KeywordSpotter, KeywordSpotterConfig};

const SAMPLE_RATE: i32 = 16_000;
const CHUNK_BYTES: usize = 3_200; // 100 ms of 16-bit mono
// At the default of 1.0, clearly spoken commands are often missed
const PHRASE_BOOST: f32 = 2.0;
// The default of 4 loses commands early on, because they all start with the same words
const CANDIDATES: i32 = 32;

pub struct Listener {
    spotter: KeywordSpotter,
}

impl Listener {
    /// Takes phrases as sounds, see [`Lexicon::sounds`](crate::phrases::Lexicon::sounds).
    pub fn new(model_dir: &Path, phrases: &[String]) -> Result<Self, Box<dyn Error>> {
        let file = |name: &str| Some(model_dir.join(name).to_string_lossy().into_owned());

        let mut config = KeywordSpotterConfig::default();
        let model = &mut config.model_config;
        model.transducer.encoder = file("encoder-epoch-13-avg-2-chunk-16-left-64.int8.onnx");
        model.transducer.decoder = file("decoder-epoch-13-avg-2-chunk-16-left-64.onnx");
        model.transducer.joiner = file("joiner-epoch-13-avg-2-chunk-16-left-64.int8.onnx");
        model.tokens = file("tokens.txt");
        model.num_threads = 1;
        config.keywords_score = PHRASE_BOOST;
        config.max_active_paths = CANDIDATES;
        config.keywords_buf = Some(
            phrases
                .iter()
                .enumerate()
                .map(|(index, sounds)| format!("{sounds} @{index}\n"))
                .collect(),
        );

        let spotter =
            KeywordSpotter::create(&config).ok_or("could not start the speech recognizer")?;
        Ok(Self { spotter })
    }

    /// Calls `heard` with the index of each recognized phrase until the audio ends.
    pub fn run(&self, mut audio: impl Read, mut heard: impl FnMut(usize)) -> io::Result<()> {
        let stream = self.spotter.create_stream();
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
            stream.accept_waveform(SAMPLE_RATE, &samples);

            while self.spotter.is_ready(&stream) {
                self.spotter.decode(&stream);
                let result = self.spotter.get_result(&stream);
                if let Some(index) = result.and_then(|r| r.keyword.parse().ok()) {
                    self.spotter.reset(&stream);
                    heard(index);
                }
            }
        }
    }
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
    use crate::phrases::{Lexicon, WAKE_PHRASE};

    fn model_dir() -> PathBuf {
        env::var_os("HANDSOFF_MODEL_DIR").unwrap().into()
    }

    /// Returns what was heard and how many seconds after the last speech.
    fn hear(listener: &Listener, audio: &[u8]) -> Vec<(usize, f32)> {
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
            .run(counted, |index| {
                heard.push((index, read.get() as f32 / BYTES_PER_SECOND - speech_end));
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
        let listener = Listener::new(&model_dir, &phrases).unwrap();

        for (file, expected) in [("en_0.wav", 0), ("en_1.wav", 1)] {
            let audio = fs::read(model_dir.join("test_wavs").join(file)).unwrap();
            let heard: Vec<usize> = hear(&listener, &audio).iter().map(|h| h.0).collect();
            assert_eq!(heard, [expected], "{file}");
        }
    }

    /// Expects `recordings/commands/<command>-<take>.raw` and `recordings/other/*.raw`,
    /// recorded with the same options as [`record_microphone`].
    #[test]
    #[ignore = "needs your own recordings"]
    fn recognizes_recordings() {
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
        let model_dir = model_dir();
        let lexicon = Lexicon::load(&model_dir).unwrap();
        let phrases: Vec<String> = commands
            .iter()
            .map(|command| lexicon.sounds(&format!("{WAKE_PHRASE} {command}")).unwrap())
            .collect();
        let listener = Listener::new(&model_dir, &phrases).unwrap();

        let (right, false_triggers) = thread::scope(|scope| {
            let other: Vec<_> = raw_files("recordings/other")
                .into_iter()
                .map(|path| {
                    let listener = &listener;
                    scope.spawn(move || {
                        let audio = fs::read(&path).unwrap();
                        let seconds = audio.len() / 32_000;
                        let triggers = hear(listener, &audio).len();
                        println!("{} ({seconds} s): {triggers} triggers", path.display());
                        triggers
                    })
                })
                .collect();
            let mut right = 0;
            for path in &recordings {
                let heard = hear(&listener, &fs::read(path).unwrap());
                let expected = command_of(path);
                let ok = matches!(heard[..], [(index, _)] if commands[index] == expected);
                right += usize::from(ok);
                let heard: Vec<String> = heard
                    .iter()
                    .map(|(index, delay)| format!("{} after {delay:.2} s", commands[*index]))
                    .collect();
                println!("{} {expected}: {heard:?}", if ok { "ok  " } else { "MISS" });
            }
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
