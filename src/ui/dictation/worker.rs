use super::{Event, Phase};
use crate::{locale::tr, model::Store};
use eframe::egui::Context;
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    sync::{OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};
use tinyasr::{Models, SAMPLE_RATE, Word};
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Updates {
    send: mpsc::Sender<Event>,
    ctx: Context,
}

impl Updates {
    fn post(&self, event: Event) -> Result<()> {
        self.send.send(event)?;
        self.ctx.request_repaint();
        Ok(())
    }
}

pub(super) fn start(
    ctx: Context,
    send: mpsc::Sender<Event>,
    finish: mpsc::Receiver<()>,
) -> io::Result<()> {
    thread::Builder::new()
        .name("dictation".into())
        .spawn(move || {
            let updates = Updates { send, ctx };
            let result = dictate(&updates, finish);
            let _ = updates.post(Event::Finished(result));
        })?;
    Ok(())
}

const MODEL_URL: &str = "https://raw.githubusercontent.com/dkaraush/tinyasr/fe093cb214523821999dc66caca0a5ba0d87c07e/models";

struct Asset {
    name: &'static str,
    size: usize,
    sha256: &'static str,
}

const ASR: Asset = Asset {
    name: "en-ru-uk.tzf.gz",
    size: 33_400_935,
    sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
};
const VAD: Asset = Asset {
    name: "silero_vad.onnx.gz",
    size: 1_936_861,
    sha256: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
};

impl Asset {
    fn valid(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && format!("{:x}", Sha256::digest(bytes)) == self.sha256
    }

    fn load(&self, dir: &Path, offset: usize, updates: &Updates) -> Result<Vec<u8>> {
        let path = dir.join(self.name);
        let mut bytes = Vec::with_capacity(self.size);
        match fs::File::open(&path) {
            Ok(file) => {
                file.take(self.size as u64 + 1).read_to_end(&mut bytes)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        if !self.valid(&bytes) {
            bytes.clear();
            let progress = |len| (100 * (offset + len) / (ASR.size + VAD.size)) as u8;
            updates.post(Event::Phase(Phase::Downloading(progress(0))))?;
            let client: ureq::Agent = ureq::Agent::config_builder()
                .tls_config(crate::https::tls_config()?)
                .https_only(true)
                .timeout_global(Some(Duration::from_secs(150)))
                .build()
                .into();
            let mut response = client.get(format!("{MODEL_URL}/{}", self.name)).call()?;
            let mut reader = response
                .body_mut()
                .with_config()
                .limit(self.size as u64)
                .reader();
            let mut buffer = [0; 64 * 1024];
            loop {
                let count = reader.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                let before = progress(bytes.len());
                bytes.extend_from_slice(&buffer[..count]);
                let percent = progress(bytes.len());
                if percent != before {
                    updates.post(Event::Phase(Phase::Downloading(percent)))?;
                }
            }
            if !self.valid(&bytes) {
                return Err(tr(
                    "Размер или контрольная сумма модели не совпадает.",
                    "The model size or checksum does not match.",
                )
                .into());
            }
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            file.write_all(&bytes)?;
            file.persist(path)?;
        }
        let mut decoded = Vec::new();
        GzDecoder::new(bytes.as_slice()).read_to_end(&mut decoded)?;
        Ok(decoded)
    }
}

fn models(updates: &Updates) -> Result<&'static Models> {
    static MODELS: OnceLock<Models> = OnceLock::new();
    if let Some(models) = MODELS.get() {
        return Ok(models);
    }
    let dir = Store::data_dir()?.join("tinyasr");
    fs::create_dir_all(&dir)?;
    let asr = ASR.load(&dir, 0, updates)?;
    let vad = VAD.load(&dir, ASR.size, updates)?;
    updates.post(Event::Phase(Phase::Preparing))?;
    let mut models = Models::load(tinyasr::Files {
        asr: &asr,
        vad: &vad,
    })?;
    models.set_threads(2);
    Ok(MODELS.get_or_init(|| models))
}

fn dictate(updates: &Updates, finish: mpsc::Receiver<()>) -> std::result::Result<String, String> {
    let models = models(updates).map_err(|error| {
        format!(
            "{}\n{error}",
            tr(
                "Не удалось загрузить TinyASR. Проверьте подключение и место на диске.",
                "Could not load TinyASR. Check your connection and disk space.",
            )
        )
    })?;
    // Keep reading the microphone during TinyASR's longer full-context passes.
    let (send, audio) = mpsc::channel();
    thread::scope(|scope| {
        let mic = scope.spawn(move || {
            capture(updates, finish, send).map_err(|error| {
                format!(
                    "{}\n{error}",
                    tr(
                        "Микрофон недоступен. Проверьте подключение и разрешения Windows.",
                        "Microphone unavailable. Check the connection and Windows permissions.",
                    )
                )
            })
        });
        let result = transcribe(models, updates, audio);
        mic.join()
            .map_err(|_| tr("Запись прервалась.", "Recording was interrupted."))??;
        result
    })
}

fn transcribe(
    models: &Models,
    updates: &Updates,
    audio: mpsc::Receiver<Vec<f32>>,
) -> std::result::Result<String, String> {
    let options = tinyasr::Options {
        start_lang: tr("ru", "en").into(),
        ..Default::default()
    };
    let mut session = tinyasr::Session::new(models, &["ru", "en"], options);
    let mut transcript = Transcript::default();
    for samples in audio {
        let events = session.push(&samples);
        if !events.is_empty() {
            transcript.apply(events);
            updates
                .post(Event::Preview(transcript.text.clone()))
                .map_err(|e| e.to_string())?;
        }
    }
    transcript.apply(session.finish());
    let text = transcript.text[..transcript.committed].trim();
    if text.is_empty() {
        return Err(tr(
            "Речь не распознана. Нажмите на микрофон и попробуйте ещё раз.",
            "No speech detected. Click the microphone to try again.",
        )
        .into());
    }
    Ok(text.to_owned())
}

fn open_microphone() -> Result<wasapi::AudioClient> {
    // init_mta keeps the apartment alive for the lifetime of the process.
    static MTA: OnceLock<windows_core::Result<()>> = OnceLock::new();
    MTA.get_or_init(windows_core::init_mta).clone()?;
    let device = DeviceEnumerator::new()?.get_default_device(Direction::Capture)?;
    let mut client = device.get_iaudioclient()?;
    let format = WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, 1, None);
    let mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: 10_000_000,
    };
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    Ok(client)
}

fn capture(
    updates: &Updates,
    finish: mpsc::Receiver<()>,
    audio: mpsc::Sender<Vec<f32>>,
) -> Result<()> {
    if finish.try_recv() != Err(mpsc::TryRecvError::Empty) {
        return Ok(());
    }
    let client = open_microphone()?;
    let input = client.get_audiocaptureclient()?;
    let mut packet = vec![0; client.get_buffer_size()? as usize * size_of::<f32>()];
    if finish.try_recv() != Err(mpsc::TryRecvError::Empty) {
        return Ok(());
    }
    client.start_stream()?;
    updates.post(Event::Phase(Phase::Listening(Instant::now())))?;
    let mut last_audio = Instant::now();
    loop {
        let done = match finish.recv_timeout(Duration::from_millis(60)) {
            Ok(()) => true,
            Err(mpsc::RecvTimeoutError::Timeout) => false,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                client.stop_stream()?;
                return Ok(());
            }
        };
        if done {
            client.stop_stream()?;
        }
        let mut samples = Vec::new();
        while input
            .get_next_packet_size()?
            .is_some_and(|frames| frames > 0)
        {
            let (frames, _) = input.read_from_device(&mut packet)?;
            samples.extend(
                packet.as_chunks::<4>().0[..frames as usize]
                    .iter()
                    .map(|bytes| f32::from_le_bytes(*bytes).clamp(-1.0, 1.0)),
            );
        }
        if !samples.is_empty() {
            last_audio = Instant::now();
            let power = samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32;
            updates.post(Event::Level(
                ((10.0 * power.log10() + 60.0) / 48.0).clamp(0.0, 1.0),
            ))?;
            audio.send(samples)?;
        } else if !done && last_audio.elapsed() > Duration::from_secs(3) {
            return Err(tr(
                "Нет данных с микрофона.",
                "The microphone is not providing audio.",
            )
            .into());
        }
        if done {
            return Ok(());
        }
    }
}

#[derive(Default)]
struct Transcript {
    text: String,
    committed: usize,
}

impl Transcript {
    fn apply(&mut self, events: Vec<tinyasr::Event>) {
        use tinyasr::Event::*;
        for event in events {
            let replace = matches!(event, Replace(_));
            match event {
                Commit(words) | Replace(words) => {
                    if replace {
                        self.text.clear();
                    } else {
                        self.text.truncate(self.committed);
                    }
                    self.append(words);
                    self.committed = self.text.len();
                }
                Partial { open, tail } => {
                    self.text.truncate(self.committed);
                    self.append(open);
                    self.append(tail);
                }
                Language(_) | Eou { .. } => {}
            }
        }
    }

    fn append(&mut self, words: Vec<Word>) {
        for word in words {
            if !word.join && !self.text.is_empty() {
                self.text.push(' ');
            }
            self.text.push_str(&word.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tinyasr::Event::{Commit, Partial, Replace};

    #[test]
    fn revisions_replace_the_preview_without_repeating_committed_words() {
        let word = |text: &str, join| Word {
            text: text.into(),
            start: 0.0,
            end: 1.0,
            join,
        };
        let mut transcript = Transcript::default();
        transcript.apply(vec![
            Commit(vec![word("Объясни", false)]),
            Partial {
                open: vec![word("этот", false)],
                tail: vec![word("кот", false)],
            },
        ]);
        assert_eq!(transcript.text, "Объясни этот кот");
        transcript.apply(vec![Commit(vec![
            word("этот", false),
            word("код", false),
            word(".", true),
        ])]);
        assert_eq!(transcript.text, "Объясни этот код.");
        transcript.apply(vec![Replace(vec![word("Объясни код.", false)])]);
        assert_eq!(&transcript.text[..transcript.committed], "Объясни код.");
    }
}
