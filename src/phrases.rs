use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use crate::{config, grid::GridCommand};

/// Comes before every command, unless the user chose another one.
pub const DEFAULT_WAKE_PHRASE: &str = "Hey Linux";

pub const WORKSPACES: [&str; 10] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];

/// What can be said without the wake phrase while the grid is open.
pub const GRID_WORDS: [(&str, GridCommand); 12] = [
    ("one", GridCommand::Zoom(1)),
    ("two", GridCommand::Zoom(2)),
    ("three", GridCommand::Zoom(3)),
    ("four", GridCommand::Zoom(4)),
    ("five", GridCommand::Zoom(5)),
    ("six", GridCommand::Zoom(6)),
    ("seven", GridCommand::Zoom(7)),
    ("eight", GridCommand::Zoom(8)),
    ("nine", GridCommand::Zoom(9)),
    ("back", GridCommand::Back),
    ("click", GridCommand::Click),
    ("cancel", GridCommand::Cancel),
];

// Words that the dictionary lacks, or gives sounds the model does not hear
const CORRECTIONS: &str = "FIREFOX F AY1 ER0 F AA1 K S\nGHOSTTY G OW1 S T IY1\nCLOSE K L OW1 Z\n";

/// Pronunciations of English words, in the sounds the speech model knows.
pub struct Lexicon {
    words: HashMap<String, String>,
}

impl Lexicon {
    pub fn load(model_dir: &Path) -> Result<Self, String> {
        let read = |name| {
            let path = model_dir.join(name);
            fs::read_to_string(&path).map_err(|e| format!("could not read {}: {e}", path.display()))
        };
        Ok(Self::parse(
            &(read("en.phone")? + "\n" + CORRECTIONS),
            &read("tokens.txt")?,
        ))
    }

    // sherpa-onnx exits the whole process on an unknown sound, so words that use one are left out.
    pub(crate) fn parse(dictionary: &str, tokens: &str) -> Self {
        let known: HashSet<&str> = tokens
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        let words = dictionary
            .lines()
            .filter_map(|line| line.trim().split_once(char::is_whitespace))
            .map(|(word, sounds)| (word.to_uppercase(), sounds.trim().to_owned()))
            .filter(|(_, sounds)| sounds.split_whitespace().all(|s| known.contains(s)))
            .collect();
        Self { words }
    }

    /// Returns `None` if any word is missing from the dictionary.
    pub fn sounds(&self, phrase: &str) -> Option<String> {
        let phrase = phrase.to_uppercase();
        let sounds = phrase
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|word| !word.is_empty())
            .map(|word| self.words.get(word).map(String::as_str))
            .collect::<Option<Vec<_>>>()?;
        (!sounds.is_empty()).then(|| sounds.join(" "))
    }

    /// For the words of built-in commands, which must be in the dictionary.
    pub fn command_sounds(&self, command: &str) -> Result<String, String> {
        self.sounds(command)
            .ok_or_else(|| format!("the dictionary lacks a word of \"{command}\""))
    }
}

pub fn parse_wake_phrase(text: &str, lexicon: &Lexicon) -> Result<String, String> {
    let mut lines = config::lines(text);
    let phrase = lines.next().unwrap_or(DEFAULT_WAKE_PHRASE);
    if lines.next().is_some() {
        return Err("expected only one wake phrase".to_owned());
    }
    if lexicon.sounds(phrase).is_none() {
        return Err(format!(
            "no known pronunciation for \"{phrase}\", try English words that sound like it"
        ));
    }
    Ok(phrase.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lexicon() -> Lexicon {
        Lexicon::parse(
            "HEY HH EY1\nLINUX L IH1 N\nOPEN OW1 P AH0 N\nFIREFOX F AY1 ER0 F AO2 K S\nODD XX1 N\n",
            "<blk> 0\nOW1 1\nP 2\nAH0 3\nN 4\nF 5\nAY1 6\nER0 7\nAO2 8\nK 9\nS 10\nHH 11\nEY1 12\nL 13\nIH1 14\n",
        )
    }

    #[test]
    fn turns_words_into_sounds() {
        assert_eq!(
            lexicon().sounds("open Firefox").as_deref(),
            Some("OW1 P AH0 N F AY1 ER0 F AO2 K S")
        );
    }

    #[test]
    fn ignores_punctuation() {
        assert_eq!(lexicon().sounds("Open!"), lexicon().sounds("open"));
    }

    #[test]
    fn rejects_unknown_words() {
        assert_eq!(lexicon().sounds("open ghostty"), None);
        assert_eq!(lexicon().sounds("++"), None);
    }

    #[test]
    fn reads_the_wake_phrase() {
        let parse = |text| parse_wake_phrase(text, &lexicon());
        assert_eq!(parse("").unwrap(), DEFAULT_WAKE_PHRASE);
        assert_eq!(parse("# mine\n\nOpen Firefox\n").unwrap(), "Open Firefox");
        assert!(parse("ghostty").is_err());
        assert!(parse("open\nfirefox").is_err());
    }

    #[test]
    fn leaves_out_words_with_sounds_the_model_lacks() {
        assert_eq!(lexicon().sounds("odd"), None);
    }
}
