use crate::{FeatherWindow, Result};
use librespot_playback::{
    NUM_CHANNELS, SAMPLE_RATE,
    decoder::{AudioDecoder, AudioPacket, SymphoniaDecoder},
};
use rodio::{OutputStream, OutputStreamBuilder, Sink, Source};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::RefCell,
    fs::File,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use symphonia::core::probe::Hint;

// Rodio pulls packets from Librespot on the audio thread, not the Slint event loop.
struct Samples {
    decoder: SymphoniaDecoder,
    packet: std::vec::IntoIter<f64>,
    failed: Arc<AtomicBool>,
}

impl Samples {
    fn open(path: &Path) -> Result<Self> {
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
            hint.with_extension(ext);
        }
        Ok(Self {
            decoder: SymphoniaDecoder::new(File::open(path)?, hint)?,
            packet: Vec::new().into_iter(),
            failed: Arc::default(),
        })
    }
}

impl Iterator for Samples {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        loop {
            if let Some(sample) = self.packet.next() {
                return Some(sample as f32);
            }
            match self.decoder.next_packet() {
                Ok(Some((_, AudioPacket::Samples(data)))) => self.packet = data.into_iter(),
                Ok(None) => return None,
                _ => {
                    self.failed.store(true, Ordering::Relaxed);
                    return None;
                }
            }
        }
    }
}

impl Source for Samples {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        NUM_CHANNELS.into()
    }
    fn sample_rate(&self) -> u32 {
        SAMPLE_RATE
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

struct Playing {
    sink: Sink,
    failed: Arc<AtomicBool>,
    _stream: OutputStream,
}

#[derive(Default)]
struct Player {
    path: Option<PathBuf>,
    playing: Option<Playing>,
    native: Option<crate::native::Native>,
    session: crate::session::Shared,
}

impl Player {
    fn play(&mut self, ui: &FeatherWindow, path: PathBuf) {
        self.playing = None;
        self.native = None;
        ui.set_elapsed("0:00".into());
        ui.set_filename(
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .as_ref()
                .into(),
        );
        self.path = Some(path.clone());
        ui.set_has_file(true);
        ui.set_paused(false);
        ui.set_active(false);
        let Ok(source) = Samples::open(&path) else {
            ui.set_local_status("Falha ao abrir. Use estéreo a 44,1 kHz.".into());
            return;
        };
        let session = self
            .session
            .lock()
            .unwrap()
            .as_ref()
            .map(|c| c.session.clone());
        if let Some(session) = session
            && !session.is_invalid()
            && let Ok(native) = crate::native::Native::open(session, &path, ui.get_level())
        {
            self.native = Some(native);
            ui.set_active(true);
            ui.set_local_status("Carregando arquivo no Librespot…".into());
            return;
        }
        let Ok(stream) = OutputStreamBuilder::open_default_stream() else {
            ui.set_local_status("Saída de áudio indisponível.".into());
            return;
        };
        let sink = Sink::connect_new(stream.mixer());
        sink.set_volume(ui.get_level() / 100.);
        let failed = source.failed.clone();
        sink.append(source);
        self.playing = Some(Playing {
            sink,
            failed,
            _stream: stream,
        });
        ui.set_active(true);
        ui.set_local_status("Em reprodução".into());
    }
}

pub fn attach(window: &FeatherWindow, session: crate::session::Shared) -> Timer {
    let player = Rc::new(RefCell::new(Player {
        session,
        ..Default::default()
    }));
    let weak = window.as_weak();
    let handle = player.clone();
    window.on_open_file(move || {
        let Some(ui) = weak.upgrade() else { return };
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Música", &["mp3", "flac", "ogg"])
            .pick_file()
        {
            handle.borrow_mut().play(&ui, path);
        }
    });
    let weak = window.as_weak();
    let handle = player.clone();
    window.on_toggle(move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut player = handle.borrow_mut();
        if let Some(native) = &player.native {
            if native.paused {
                native.player.play();
            } else {
                native.player.pause();
            }
        } else if let Some(current) = &player.playing {
            if current.sink.is_paused() {
                current.sink.play();
                ui.set_local_status("Em reprodução".into());
            } else {
                current.sink.pause();
                ui.set_local_status("Pausada".into());
            }
            ui.set_paused(current.sink.is_paused());
        } else if let Some(path) = player.path.clone() {
            player.play(&ui, path);
        }
    });
    let weak = window.as_weak();
    let handle = player.clone();
    window.on_stop_local(move || {
        handle.borrow_mut().playing = None;
        if let Some(native) = handle.borrow_mut().native.take() {
            native.player.stop();
        }
        if let Some(ui) = weak.upgrade() {
            ui.set_active(false);
            ui.set_elapsed("0:00".into());
            ui.set_local_status("Parada".into());
        }
    });
    let timer = Timer::default();
    let weak = window.as_weak();
    timer.start(TimerMode::Repeated, Duration::from_millis(150), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut player = player.borrow_mut();
        if let Some(native) = &mut player.native {
            use librespot_playback::player::PlayerEvent::*;
            native.volume(ui.get_level());
            let mut ended = None;
            while let Ok(event) = native.events.try_recv() {
                let position = match event {
                    Playing { position_ms, .. } => {
                        native.paused = false;
                        ui.set_paused(false);
                        ui.set_local_status("Em reprodução · Librespot".into());
                        position_ms
                    }
                    Paused { position_ms, .. } => {
                        native.paused = true;
                        ui.set_paused(true);
                        ui.set_local_status("Pausada · Librespot".into());
                        position_ms
                    }
                    PositionChanged { position_ms, .. } => position_ms,
                    EndOfTrack { .. } | Stopped { .. } => {
                        ended = Some("Finalizada");
                        break;
                    }
                    Unavailable { .. } => {
                        ended = Some("Arquivo indisponível");
                        break;
                    }
                    _ => continue,
                };
                ui.set_elapsed(format!("{}:{:02}", position / 60000, position / 1000 % 60).into());
            }
            if native.player.is_invalid() {
                ended = Some("Falha na saída do Librespot");
            }
            if let Some(status) = ended {
                ui.set_active(false);
                ui.set_local_status(status.into());
                player.native = None;
            }
            return;
        }
        let Some(current) = &player.playing else {
            return;
        };
        current.sink.set_volume(ui.get_level() / 100.);
        if current.sink.empty() {
            let failed = current.failed.load(Ordering::Relaxed);
            ui.set_local_status(
                if failed {
                    "Erro de decodificação"
                } else {
                    "Finalizada"
                }
                .into(),
            );
            ui.set_active(false);
            player.playing = None;
        } else {
            let seconds = current.sink.get_pos().as_secs();
            ui.set_elapsed(format!("{}:{:02}", seconds / 60, seconds % 60).into());
        }
    });
    timer
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_file_is_rejected() {
        assert!(Samples::open(Path::new("")).is_err());
    }

    #[test]
    #[ignore = "requer FEATHER_TEST_AUDIO e uma saída de áudio"]
    fn local_transport() {
        let path = std::env::var_os("FEATHER_TEST_AUDIO").unwrap();
        let mut audio = Samples::open(Path::new(&path)).unwrap();
        assert!(audio.by_ref().take(441000).any(|s| s.abs() > 0.0001));
        assert!(!audio.failed.load(Ordering::Relaxed));
        let stream = OutputStreamBuilder::open_default_stream().unwrap();
        let sink = Sink::connect_new(stream.mixer());
        sink.set_volume(0.);
        sink.append(Samples::open(Path::new(&path)).unwrap());
        let wait = || std::thread::sleep(Duration::from_millis(350));
        wait();
        sink.pause();
        wait();
        let position = sink.get_pos();
        assert!(position > Duration::ZERO);
        wait();
        assert_eq!(position, sink.get_pos());
        sink.play();
        wait();
        assert!(sink.get_pos() > position);
        sink.stop();
        wait();
        assert!(sink.empty());
    }
}
