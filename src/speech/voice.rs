//! Local-only voice preferences and opt-in transcript playback.
use super::*;
use anyhow::ensure;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VoicePreferences {
    pub input: String,
    pub suppress_noise: bool,
    pub stop_on_silence: bool,
    /// One spoken phrase = preferred spelling per line. Never sent as a prompt.
    pub vocabulary: String,
}

impl VoicePreferences {
    pub fn validate(&self) -> Result<()> {
        crate::recording::validate_input(&self.input)?;
        self.rules()?;
        Ok(())
    }

    fn rules(&self) -> Result<Vec<(&str, &str)>> {
        ensure!(
            self.vocabulary.len() <= 4096,
            "Keep vocabulary within 4096 bytes."
        );
        let mut rules = Vec::new();
        for (i, line) in self.vocabulary.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let (from, to) = line.split_once('=').unwrap_or_default();
            let (from, to) = (from.trim(), to.trim());
            ensure!(
                !from.is_empty() && !to.is_empty() && from.len() <= 96 && to.len() <= 96,
                "Use spoken phrase = spelling on line {} (up to 96 bytes each).",
                i + 1
            );
            ensure!(rules.len() < 64, "Use up to 64 vocabulary entries.");
            rules.push((from, to));
        }
        rules.sort_by_key(|(phrase, _)| std::cmp::Reverse(phrase.len()));
        Ok(rules)
    }

    /// A single, non-cascading pass, matching whole words only. Preserve
    /// punctuation, non-ASCII boundaries, and the original if expansion is too large.
    pub fn correct(&self, text: &str) -> String {
        let Ok(rules) = self.rules() else {
            return text.to_owned();
        };
        if rules.is_empty() {
            return text.to_owned();
        }
        let word = |ch: char| ch.is_alphanumeric() || ch == '_';
        let mut result = String::with_capacity(text.len());
        let mut rest = text;
        let mut prev_word = false;
        while let Some(ch) = rest.chars().next() {
            let replacement = (!prev_word)
                .then(|| {
                    rules.iter().find(|(phrase, _)| {
                        rest.get(..phrase.len())
                            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(phrase))
                            && !rest[phrase.len()..].starts_with(word)
                    })
                })
                .flatten();
            if let Some((phrase, spelling)) = replacement {
                rest = &rest[phrase.len()..];
                result.push_str(spelling);
                prev_word = phrase.ends_with(word);
            } else {
                rest = &rest[ch.len_utf8()..];
                result.push(ch);
                prev_word = word(ch);
            }
            if result.len() > MAX_TRANSCRIPT_BYTES {
                return text.to_owned();
            }
        }
        result
    }
}

/// Local system synthesis only. Never place the transcript in arguments,
/// shell source, temporary files or diagnostics.
pub fn speak(text: &str, cancel: &AtomicBool) -> Result<()> {
    check_cancel(cancel, "Playback")?;
    ensure!(
        !text.trim().is_empty() && text.len() <= 4096,
        "Read aloud supports 1–4096 bytes of text."
    );
    #[cfg(all(unix, not(target_os = "macos")))]
    let command = {
        let dirs = host::split_absolute_path_entries(
            Platform::current(),
            &env::var_os("PATH").unwrap_or_default(),
        );
        let path = ["espeak-ng", "espeak"]
            .into_iter()
            .find_map(|name| {
                dirs.iter()
                    .map(|dir| dir.join(name))
                    .find(|path| is_executable_file(path))
            })
            .context("Install espeak-ng or espeak for local playback.")?;
        let mut command = Command::new(path);
        command.args(["--stdin", "-b", "1"]);
        command
    };
    #[cfg(target_os = "macos")]
    let command = Command::new("/usr/bin/say");
    #[cfg(windows)]
    let command = {
        let root =
            PathBuf::from(env::var_os("SystemRoot").context("Missing Windows system directory")?);
        ensure!(
            root.is_absolute(),
            "Expected an absolute Windows system directory"
        );
        let mut command =
            Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        command.args(["-NoProfile","-NonInteractive","-Command", r#"$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Speech; [Console]::InputEncoding=[Text.Encoding]::UTF8; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak([Console]::In.ReadToEnd())"#]);
        command
    };
    play(command, text, cancel)
}

fn play(mut command: Command, text: &str, cancel: &AtomicBool) -> Result<()> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child =
        host::ManagedChild::spawn(command).context("Couldn't start local speech output")?;
    let mut stdin = child
        .child_mut()
        .stdin
        .take()
        .context("Missing playback input")?;
    let data = text.as_bytes().to_vec();
    let write = thread::Builder::new()
        .name("looseleaf-playback-input".into())
        .spawn(move || stdin.write_all(&data))?;
    let started = Instant::now();
    loop {
        check_cancel(cancel, "Playback")?;
        ensure!(
            started.elapsed() < Duration::from_secs(180),
            "Playback timed out."
        );
        if let Some(status) = child.poll_exit()? {
            ensure!(
                status.success() && matches!(write.join(), Ok(Ok(()))),
                "Local speech playback failed."
            );
            return Ok(());
        }
        thread::sleep(CANCEL_POLL_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vocabulary_uses_longest_phrases_and_never_rewrites_its_own_output() {
        let mut preferences = VoicePreferences {
            vocabulary: "looseleaf=Looseleaf\nlooseleaf graph=LooseleafGraph\nLooseleafGraph=other\nfoo=bar\n猫=cat".into(),
            ..Default::default()
        };
        assert_eq!(
            preferences.correct("LOOSELEAF graph! looseleaf, looseleaflet. caféfoo foo_2 foo 猫."),
            "LooseleafGraph! Looseleaf, looseleaflet. caféfoo foo_2 bar cat."
        );
        preferences.vocabulary = "x=".into();
        assert!(preferences.validate().is_err());
        assert_eq!(preferences.correct("unchanged"), "unchanged");
        preferences.vocabulary = "x=y\n".repeat(65);
        assert!(preferences.validate().is_err());
        preferences.vocabulary = format!("x={}", "y".repeat(96));
        let input = "x ".repeat(4096);
        assert_eq!(preferences.correct(&input), input);
    }

    #[cfg(unix)]
    #[test]
    fn playback_uses_private_stdin_and_handles_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let mut command = Command::new("sh");
        command
            .current_dir(dir.path())
            .args(["-c", "test \"$#\" = 0 && cat > received"]);
        let payload = "$(touch injected) --help; hello";
        play(command, payload, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("received")).unwrap(),
            payload
        );
        assert!(!dir.path().join("injected").exists());
        assert!(speak(payload, &AtomicBool::new(true)).is_err());
        assert!(speak(&"a".repeat(4097), &AtomicBool::new(false)).is_err());
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 10"]);
        let now = Instant::now();
        assert!(play(command, payload, &AtomicBool::new(true)).is_err());
        assert!(now.elapsed() < Duration::from_secs(3));
    }
}
