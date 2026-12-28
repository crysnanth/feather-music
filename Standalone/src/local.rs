use crate::{FeatherWindow, Result};
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::RefCell,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

fn decode(path: &Path) -> Result<Decoder<BufReader<File>>> {
    Ok(Decoder::try_from(File::open(path)?)?)
}

struct Playing {
    sink: Sink,
    _stream: OutputStream,
}

#[derive(Default)]
struct Player {
    files: Vec<PathBuf>,
    current: usize,
    playing: Option<Playing>,
}

impl Player {
    fn replace(&mut self, ui: &FeatherWindow, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let names = files
            .iter()
            .map(|p| {
                slint::SharedString::from(
                    p.file_name().unwrap_or_default().to_string_lossy().as_ref(),
                )
            })
            .collect::<Vec<_>>();
        ui.set_files(slint::ModelRc::new(slint::VecModel::from(names)));
        self.files = files;
        self.play(ui, 0);
    }
    fn play(&mut self, ui: &FeatherWindow, index: usize) {
        let Some(path) = self.files.get(index) else {
            return;
        };
        self.playing = None;
        self.current = index;
        ui.set_current(index as i32);
        ui.set_elapsed("0:00".into());
        ui.set_filename(
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .as_ref()
                .into(),
        );
        ui.set_has_file(true);
        ui.set_paused(false);
        ui.set_active(false);
        let Ok(source) = decode(path) else {
            ui.set_local_status("Não foi possível ler este arquivo de áudio.".into());
            return;
        };
        let Ok(stream) = OutputStreamBuilder::open_default_stream() else {
            ui.set_local_status("Saída de áudio indisponível.".into());
            return;
        };
        let sink = Sink::connect_new(stream.mixer());
        sink.set_volume(ui.get_level() / 100.);
        sink.append(source);
        self.playing = Some(Playing {
            sink,
            _stream: stream,
        });
        ui.set_active(true);
        ui.set_local_status("Em reprodução".into());
    }
}

pub fn attach(window: &FeatherWindow, paths: Vec<PathBuf>) -> Timer {
    let player = Rc::new(RefCell::new(Player::default()));
    player.borrow_mut().replace(window, paths);
    let weak = window.as_weak();
    let handle = player.clone();
    window.on_choose(move |i| {
        if let Some(ui) = weak.upgrade()
            && let Ok(index) = usize::try_from(i)
        {
            handle.borrow_mut().play(&ui, index);
        }
    });
    let weak = window.as_weak();
    let handle = player.clone();
    window.on_open_file(move || {
        let Some(ui) = weak.upgrade() else { return };
        if let Some(files) = rfd::FileDialog::new()
            .add_filter("Música", &["mp3", "flac", "ogg", "wav"])
            .pick_files()
        {
            handle.borrow_mut().replace(&ui, files);
        }
    });
    let weak = window.as_weak();
    let handle = player.clone();
    window.on_toggle(move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut player = handle.borrow_mut();
        if let Some(current) = &player.playing {
            if current.sink.is_paused() {
                current.sink.play();
                ui.set_local_status("Em reprodução".into());
            } else {
                current.sink.pause();
                ui.set_local_status("Pausada".into());
            }
            ui.set_paused(current.sink.is_paused());
        } else {
            let index = player.current;
            player.play(&ui, index);
        }
    });
    let weak = window.as_weak();
    let handle = player.clone();
    window.on_stop_local(move || {
        handle.borrow_mut().playing = None;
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
        let Some(current) = &player.playing else {
            return;
        };
        current.sink.set_volume(ui.get_level() / 100.);
        if current.sink.empty() {
            player.playing = None;
            let next = player.current + 1;
            if next < player.files.len() {
                player.play(&ui, next);
            } else {
                ui.set_local_status("Fila finalizada".into());
                ui.set_active(false);
            }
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
        assert!(decode(Path::new("")).is_err());
    }

    #[test]
    #[ignore = "requer FEATHER_TEST_AUDIO e uma saída de áudio"]
    fn local_transport() {
        let path = std::env::var_os("FEATHER_TEST_AUDIO").unwrap();
        let mut audio = decode(Path::new(&path)).unwrap();
        assert!(audio.by_ref().take(441000).any(|s| s.abs() > 0.0001));

        let stream = OutputStreamBuilder::open_default_stream().unwrap();
        let sink = Sink::connect_new(stream.mixer());
        sink.set_volume(0.);
        sink.append(decode(Path::new(&path)).unwrap());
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
