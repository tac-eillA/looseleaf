//! Local GGUF recognition. Only one native session is resident. All loading,
//! verification and inference occur on Dictate's cancellable worker threads.
use super::*;
use crate::recording::Clip;
use anyhow::ensure;
use serde::{Deserialize, Serialize};
use std::sync::{MutexGuard, TryLockError, mpsc::Receiver};
use transcribe_cpp::{
    Backend, CancelToken, Model, ModelOptions, RunOptions, Session, SessionOptions, StreamOptions,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpeechModel {
    Parakeet,
    Whisper,
    WhisperCli,
}

struct Artifact {
    filename: &'static str,
    url: &'static str,
    bytes: u64,
    sha256: &'static str,
}

impl SpeechModel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Parakeet => "Parakeet Unified English",
            Self::Whisper => "Whisper large-v3-turbo",
            Self::WhisperCli => "Whisper CLI",
        }
    }

    pub fn size(self) -> &'static str {
        match self {
            Self::Parakeet => "731 MB",
            Self::Whisper => "886 MB",
            Self::WhisperCli => "574 MB",
        }
    }

    fn artifact(self) -> Option<Artifact> {
        Some(match self {
            Self::WhisperCli => return None,
            Self::Parakeet => Artifact {
                filename: "parakeet-unified-en-0.6b-Q8_0.gguf",
                url: "https://huggingface.co/handy-computer/parakeet-unified-en-0.6b-gguf/resolve/7e948f21b7bdbac698d3318db9d350f1096f3b6c/parakeet-unified-en-0.6b-Q8_0.gguf",
                bytes: 731_357_568,
                sha256: "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795",
            },
            Self::Whisper => Artifact {
                filename: "whisper-large-v3-turbo-Q8_0.gguf",
                url: "https://huggingface.co/handy-computer/whisper-large-v3-turbo-gguf/resolve/d222c9f621c1128299248f2ded4d8a1820519780/whisper-large-v3-turbo-Q8_0.gguf",
                bytes: 886_381_824,
                sha256: "d5e65f2b0828802ae2c231673d31982cebe3a778c95d9494a9f3efee6bd17448",
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeechSettings {
    pub model: SpeechModel,
    pub cpu_only: bool,
}

impl SpeechSettings {
    /// Keep existing CLI installations and custom model overrides usable on upgrade.
    pub fn initial() -> Self {
        let model = if tool_override(ENV_MODEL).is_some()
            || tool_override(ENV_CLI).is_some()
            || status().is_ok()
        {
            SpeechModel::WhisperCli
        } else {
            SpeechModel::Parakeet
        };
        Self {
            model,
            cpu_only: false,
        }
    }

    /// Check only the local file metadata (and executable for CLI speech).
    /// Dictate performs the full checksum and device check before decoding.
    pub fn model_present(self) -> Result<bool> {
        match self.model.artifact() {
            Some(asset) => asset.present(&models_dir()?.join(asset.filename)),
            None => Ok(status().is_ok()),
        }
    }

    pub fn install(self, cancel: &AtomicBool) -> Result<()> {
        let Some(asset) = self.model.artifact() else {
            return provision(cancel);
        };
        let _guard = ProvisionGuard::acquire()?;
        check_cancel(cancel, "speech model download")?;
        let dir = models_dir()?;
        let path = dir.join(asset.filename);
        if asset.present(&path)? {
            return asset.verify(&path, cancel);
        }
        fs::create_dir_all(&dir)?;
        download_model(
            begin_https_download(asset.url)?,
            asset.url,
            &dir,
            &path,
            asset.bytes,
            asset.sha256,
            cancel,
            false,
        )
    }

    /// Remove only a verified Looseleaf download. Custom paths, packaged files,
    /// symlinks and unexpected contents never become deletion candidates.
    pub fn remove_download(self, cancel: &AtomicBool) -> Result<()> {
        let _guard = ProvisionGuard::acquire()?;
        check_cancel(cancel, "Model removal")?;
        let asset = match self.model.artifact() {
            Some(asset) => asset,
            None => {
                ensure!(
                    tool_override(ENV_MODEL).is_none(),
                    "Custom models cannot be removed here."
                );
                Artifact {
                    filename: DEFAULT_MODEL_FILE,
                    url: DEFAULT_MODEL_URL,
                    bytes: DEFAULT_MODEL_BYTES,
                    sha256: DEFAULT_MODEL_SHA256,
                }
            }
        };
        let mut cache = lock_cache(cancel)?;
        if cache
            .as_ref()
            .is_some_and(|engine| engine.settings.model == self.model)
        {
            *cache = None;
        }
        asset.remove(&models_dir()?, cancel)?;
        if self.model == SpeechModel::WhisperCli
            && let Ok(mut cached) = verified_cache().lock()
        {
            *cached = None;
        }
        Ok(())
    }

    pub fn prepare(self, cancel: &AtomicBool) -> Result<String> {
        if self.model == SpeechModel::WhisperCli {
            *lock_cache(cancel)? = None;
            return status();
        }
        self.with_engine(cancel, |engine| {
            Ok(format!(
                "Ready · {} · {}",
                self.model.name(),
                engine.session.model().backend()
            ))
        })
    }

    pub fn transcribe(self, path: &Path, cancel: &AtomicBool) -> Result<String> {
        if self.model == SpeechModel::WhisperCli {
            return transcribe(path, cancel);
        }
        let info = validate_wav(path)?;
        self.with_engine(cancel, |engine| engine.batch(path, info, cancel))
    }

    fn with_engine<T>(
        self,
        cancel: &AtomicBool,
        work: impl FnOnce(&mut Engine) -> Result<T>,
    ) -> Result<T> {
        let asset = self
            .model
            .artifact()
            .context("Select a native speech model")?;
        let path = models_dir()?.join(asset.filename);
        let mut cache = lock_cache(cancel)?;
        if cache.as_ref().is_some_and(|e| e.settings != self) {
            *cache = None;
        }
        ensure!(
            asset.present(&path)?,
            "Speech model is not installed at {}",
            path.display()
        );
        let stamp = model_stamp(&path)?;
        let fresh = cache.as_ref().is_none_or(|e| e.stamp != stamp);
        if fresh {
            *cache = None;
            asset.verify(&path, cancel)?;
            check_cancel(cancel, "speech model loading")?;
        }
        let token = CancelToken::new();
        // Bridge the existing job cancellation flag to the native decoder's
        // cooperative abort callback, including while a long run is in progress.
        thread::scope(|scope| {
            let (tx, rx) = mpsc::channel::<()>();
            let interrupt = token.clone();
            scope.spawn(move || {
                let start = Instant::now();
                while matches!(
                    rx.recv_timeout(Duration::from_millis(25)),
                    Err(RecvTimeoutError::Timeout)
                ) {
                    if cancel.load(Ordering::SeqCst) || start.elapsed() >= TRANSCRIBE_TIMEOUT {
                        interrupt.cancel();
                        break;
                    }
                }
            });
            check_cancel(cancel, "speech recognition")?;
            if fresh {
                let load = |backend| Engine::load(self, &path, backend, &token);
                let session = if self.cpu_only {
                    load(Backend::Cpu)?
                } else {
                    load(Backend::Auto).or_else(|error| {
                        if token.is_cancelled() || cancel.load(Ordering::SeqCst) {
                            return Err(error);
                        }
                        load(Backend::Cpu).with_context(|| {
                            format!(
                                "Automatic speech device failed ({error}) and CPU fallback failed"
                            )
                        })
                    })?
                };
                ensure!(
                    model_stamp(&path)? == stamp,
                    "Speech model changed during loading"
                );
                *cache = Some(Engine {
                    stamp,
                    session,
                    settings: self,
                });
            }
            let engine = cache.as_mut().context("Speech engine unavailable")?;
            engine.session.set_cancel_token(&token);
            check_cancel(cancel, "speech recognition")?;
            let result = work(engine);
            drop(tx);
            check_cancel(cancel, "speech recognition")?;
            result
        })
    }
}

impl Artifact {
    fn remove(&self, dir: &Path, cancel: &AtomicBool) -> Result<()> {
        ensure!(
            dir.parent().is_some_and(crate::disk::is_owned_real_dir)
                && crate::disk::is_owned_real_dir(dir),
            "No managed model folder found."
        );
        let path = dir.join(self.filename);
        let before =
            fs::symlink_metadata(&path).context("No downloaded copy of this model found.")?;
        ensure!(
            before.is_file() && metadata_owned_by_current_user(&before) && has_single_link(&before),
            "Only regular, privately owned model files can be removed."
        );
        self.verify(&path, cancel)?;
        let after = fs::symlink_metadata(&path)?;
        ensure!(
            after.is_file()
                && same_opened_file(&before, &after)
                && before.len() == after.len()
                && before.modified()? == after.modified()?,
            "Model changed while checking it."
        );
        check_cancel(cancel, "Model removal")?;
        fs::remove_file(&path)?;
        Ok(())
    }

    fn present(&self, path: &Path) -> Result<bool> {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        ensure!(
            meta.is_file() && meta.len() == self.bytes,
            "Speech model at {} is invalid or incomplete. Refusing to overwrite it.",
            path.display()
        );
        Ok(true)
    }
    fn verify(&self, path: &Path, cancel: &AtomicBool) -> Result<()> {
        verify_file(path, self.bytes, self.sha256, cancel).with_context(|| {
            format!(
                "Speech model at {} failed integrity verification",
                path.display()
            )
        })
    }
}

struct Engine {
    settings: SpeechSettings,
    stamp: VerifiedStamp,
    session: Session,
}

fn lock_cache(cancel: &AtomicBool) -> Result<MutexGuard<'static, Option<Engine>>> {
    static CACHE: Mutex<Option<Engine>> = Mutex::new(None);
    loop {
        check_cancel(cancel, "speech recognition")?;
        match CACHE.try_lock() {
            Ok(cache) => return Ok(cache),
            Err(TryLockError::Poisoned(_)) => bail!("Restart Looseleaf to reset the speech engine"),
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(25)),
        }
    }
}

fn samples(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair) as f32 / 32768.)
        .collect()
}

fn completed(text: &str) -> Result<String> {
    ensure!(
        text.len() <= MAX_TRANSCRIPT_BYTES,
        "Speech recognition transcript exceeded the byte limit"
    );
    let text = normalize_transcript(text);
    ensure!(
        !text.is_empty(),
        "Speech recognition produced an empty transcript (no speech detected)"
    );
    Ok(text)
}

impl Engine {
    fn load(
        settings: SpeechSettings,
        path: &Path,
        backend: Backend,
        token: &CancelToken,
    ) -> Result<Session> {
        let model = Model::load_with(
            path,
            &ModelOptions {
                backend,
                no_mmap: true,
                ..Default::default()
            },
        )?;
        let mut session = model.session_with(&SessionOptions {
            n_threads: whisper_threads() as i32,
            ..Default::default()
        })?;
        // Whisper CPU decodes a full 30-second window even for silence.
        // Keep its weights resident and reserve that work for actual speech.
        if settings.model == SpeechModel::Parakeet || !model.backend().starts_with("CPU") {
            session.set_cancel_token(token);
            session
                .run(&[0.; 24000], &RunOptions::default())
                .context("Warm up the speech model")?;
        }
        Ok(session)
    }

    fn batch(&mut self, path: &Path, info: WavInfo, cancel: &AtomicBool) -> Result<String> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(info.data_offset))?;
        // Bound resident PCM independently of the imported WAV duration.
        let mut left = info.data_bytes;
        let mut bytes = vec![0; 30 * 16000 * 2];
        let mut text = String::new();
        while left > 0 {
            check_cancel(cancel, "speech recognition")?;
            let n = left.min(bytes.len() as u64) as usize;
            file.read_exact(&mut bytes[..n])?;
            left -= n as u64;
            // A muted input or a silent tail has no words to decode.
            if bytes[..n].iter().all(|&byte| byte == 0) {
                continue;
            }
            let mut pcm = samples(&bytes[..n]);
            pcm.resize(pcm.len().max(24000), 0.);
            let result = self.session.run(&pcm, &RunOptions::default())?;
            ensure!(
                !self.session.was_truncated(),
                "Speech model truncated the transcript"
            );
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(result.text.trim());
            ensure!(
                text.len() <= MAX_TRANSCRIPT_BYTES,
                "Speech recognition transcript exceeded the byte limit"
            );
        }
        completed(&text)
    }
}

impl SpeechSettings {
    /// Follow a private capture file. Only a successfully validated Clip can
    /// finish the stream. A dropped sender discards even a plausible partial.
    pub fn live(
        self,
        pcm: File,
        finish: Receiver<Arc<Clip>>,
        cancel: &AtomicBool,
        preview: impl FnMut(String),
    ) -> Result<String> {
        let mut clip = None;
        let result = self.with_engine(cancel, |engine| {
            stream_audio(
                &mut engine.session,
                pcm,
                cancel,
                preview,
                |wait| match finish.recv_timeout(wait) {
                    Ok(audio) => {
                        clip = Some(audio.clone());
                        let bytes = validate_wav(audio.path())?.data_bytes;
                        Ok(Some(bytes))
                    }
                    Err(RecvTimeoutError::Timeout) => Ok(None),
                    Err(RecvTimeoutError::Disconnected) => bail!("Recording cancelled"),
                },
            )
        });
        // The provisional hypothesis never becomes authoritative if the
        // decoder stalled, failed, or missed any of the final PCM bytes.
        if result.is_err() {
            while clip.is_none() {
                check_cancel(cancel, "live transcription")?;
                match finish.recv_timeout(Duration::from_millis(50)) {
                    Ok(audio) => clip = Some(audio),
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => bail!("Recording cancelled"),
                }
            }
            if let Some(audio) = clip {
                return self.transcribe(audio.path(), cancel);
            }
        }
        result
    }
}

fn stream_audio(
    session: &mut Session,
    pcm: impl Read,
    cancel: &AtomicBool,
    mut preview: impl FnMut(String),
    finish: impl FnMut(Duration) -> Result<Option<u64>>,
) -> Result<String> {
    let mut stream = session.stream(&RunOptions::default(), &StreamOptions::default())?;
    let mut last = String::new();
    pump_pcm(pcm, cancel, finish, |bytes| {
        let update = stream.feed(&samples(bytes))?;
        if update.result_changed || update.committed_changed || update.tentative_changed {
            let text = stream.text().display();
            ensure!(
                text.len() <= MAX_TRANSCRIPT_BYTES,
                "Live transcript exceeded the byte limit"
            );
            if text != last {
                last = text;
                preview(last.clone());
            }
        }
        Ok(())
    })?;
    stream.finalize()?;
    completed(&stream.text().full)
}

// Wait for a validated byte count even at EOF. The recorder may still be
// writing, and its last write can race delivery of the final clip.
fn pump_pcm(
    mut pcm: impl Read,
    cancel: &AtomicBool,
    mut finish: impl FnMut(Duration) -> Result<Option<u64>>,
    mut feed: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let mut chunk = [0u8; 8192];
    let mut filled = 0;
    let mut received = 0;
    let mut expected = None;
    loop {
        check_cancel(cancel, "live transcription")?;
        let n = pcm.read(&mut chunk[filled..])?;
        if n == 0 && expected.is_some() {
            break;
        }
        received += n as u64;
        ensure!(
            received <= crate::recording::MAX_SECONDS * 32000,
            "Recording exceeds limit"
        );
        filled += n;
        // A recorder write may end in half a sample. Keep that byte for
        // the next write, even across a temporary end-of-file.
        let even = filled & !1;
        if even > 0 {
            feed(&chunk[..even])?;
            chunk.copy_within(even..filled, 0);
            filled -= even;
        }
        if expected.is_none() && n == 0 {
            expected = finish(Duration::from_millis(70))?;
        }
    }
    ensure!(
        filled == 0 && expected == Some(received),
        "Incomplete microphone stream"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_handles_little_endian_extremes_and_incomplete_pairs() {
        assert_eq!(
            samples(&[0, 128, 0, 0, 255, 127, 27]),
            vec![-1., 0., 32767. / 32768.]
        );
    }

    #[test]
    fn live_pcm_keeps_split_samples_and_drains_after_stop() {
        let mut writes = [vec![1, 2, 3], vec![], vec![4], vec![], vec![5, 6], vec![]].into_iter();
        struct Growing<F>(F);
        impl<F: FnMut() -> Vec<u8>> Read for Growing<F> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.0().as_slice().read(buf)
            }
        }
        let mut stops = [None, Some(6)].into_iter();
        let mut bytes = Vec::new();
        pump_pcm(
            Growing(|| writes.next().unwrap()),
            &AtomicBool::new(false),
            |_| Ok(stops.next().unwrap()),
            |chunk| {
                assert!(chunk.len().is_multiple_of(2));
                bytes.extend_from_slice(chunk);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(bytes, [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn live_pcm_rejects_short_unaligned_and_cancelled_captures() {
        for (len, expected) in [(2, 4), (3, 3), (4, 2)] {
            assert!(
                pump_pcm(
                    &[0u8; 4][..len],
                    &AtomicBool::new(false),
                    |_| Ok(Some(expected)),
                    |_| Ok(())
                )
                .is_err()
            );
        }
        assert!(
            pump_pcm(
                &[0u8; 4][..],
                &AtomicBool::new(true),
                |_| panic!("wait after cancel"),
                |_| panic!("feed after cancel")
            )
            .is_err()
        );
        assert!(
            pump_pcm(
                io::empty(),
                &AtomicBool::new(false),
                |_| bail!("Recording cancelled"),
                |_| Ok(())
            )
            .is_err()
        );
    }

    #[test]
    fn removal_checks_contents_and_leaves_other_files_alone() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("models");
        fs::create_dir(&dir).unwrap();
        let asset = Artifact {
            filename: "fixture",
            bytes: 3,
            url: "",
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        let path = dir.join("fixture");
        let other = root.path().join("other");
        fs::write(&other, b"abc").unwrap();
        let cancel = AtomicBool::new(false);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&other, &path).unwrap();
            assert!(asset.remove(&dir, &cancel).is_err());
            fs::remove_file(&path).unwrap();
        }
        fs::write(&path, b"xyz").unwrap();
        assert!(asset.remove(&dir, &cancel).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"xyz");
        fs::write(&path, b"abc").unwrap();
        assert!(asset.remove(&dir, &AtomicBool::new(true)).is_err());
        asset.remove(&dir, &cancel).unwrap();
        assert!(!path.exists());
        assert_eq!(fs::read(other).unwrap(), b"abc");
    }

    #[test]
    fn invalid_model_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let asset = SpeechModel::Parakeet.artifact().unwrap();
        let path = dir.path().join(asset.filename);
        assert!(!asset.present(&path).unwrap());
        fs::write(&path, b"existing").unwrap();
        assert!(asset.present(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"existing");
    }

    #[test]
    #[ignore = "requires a local model and LOOSELEAF_NATIVE_SPEECH_WAV with the speech_graph workflow phrase"]
    fn native_model_recognizes_local_speech() {
        let path = PathBuf::from(env::var_os("LOOSELEAF_NATIVE_SPEECH_WAV").unwrap());
        let settings = SpeechSettings {
            model: if env::var_os("LOOSELEAF_TEST_GGUF_WHISPER").is_some() {
                SpeechModel::Whisper
            } else {
                SpeechModel::Parakeet
            },
            cpu_only: env::var_os("LOOSELEAF_TEST_STT_CPU").is_some(),
        };
        let cancel = AtomicBool::new(false);
        if env::var_os("LOOSELEAF_TEST_INSTALL_SPEECH").is_some() {
            settings.install(&cancel).unwrap();
        }
        eprintln!("{}", settings.prepare(&cancel).unwrap());
        let batch = settings.transcribe(&path, &cancel).unwrap();
        eprintln!("Batch: {batch}");
        assert_workflow_transcript(&batch);
        if settings.model == SpeechModel::Parakeet {
            let info = validate_wav(&path).unwrap();
            let mut file = File::open(&path).unwrap();
            file.seek(SeekFrom::Start(info.data_offset)).unwrap();
            let mut updates = vec![];
            let text = settings
                .with_engine(&cancel, |engine| {
                    stream_audio(
                        &mut engine.session,
                        file.take(info.data_bytes),
                        &cancel,
                        |text| updates.push(text),
                        |_| Ok(Some(info.data_bytes)),
                    )
                })
                .unwrap();
            eprintln!("{} previews, final: {text}", updates.len());
            assert!(
                updates
                    .iter()
                    .any(|text| text.to_ascii_lowercase().contains("note")),
                "no note-taking preview: {updates:?}"
            );
            assert_workflow_transcript(&text);
        }
    }
}
