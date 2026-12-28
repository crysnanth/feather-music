use crate::Result;
use librespot_core::{Session, SpotifyUri};
use librespot_playback::{
    audio_backend,
    config::{AudioFormat, PlayerConfig},
    mixer::VolumeGetter,
    player::{Player, PlayerEventChannel},
};
use std::{
    fs::File,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use symphonia::core::{io::MediaSourceStream, meta::StandardTagKey, probe::Hint};

// Match the local URI used by Librespot's directory index. Never load a remote URI.
fn local_uri(path: &Path, extension: &str) -> Option<SpotifyUri> {
    let stream = MediaSourceStream::new(Box::new(File::open(path).ok()?), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(extension);
    let mut probe = symphonia::default::get_probe()
        .format(&hint, stream, &Default::default(), &Default::default())
        .ok()?;
    let params = &probe.format.default_track()?.codec_params;
    let duration = Duration::from_secs(params.time_base?.calc_time(params.n_frames?).seconds);
    let mut tags = probe.format.metadata();
    if tags.current().is_none() {
        tags = probe.metadata.get()?;
    }
    let revision = tags.skip_to_latest()?;
    let field = |key| {
        revision
            .tags()
            .iter()
            .rev()
            .find(|t| t.std_key == Some(key))
            .map(|t| {
                url::form_urlencoded::byte_serialize(t.value.to_string().as_bytes())
                    .collect::<String>()
            })
            .unwrap_or_default()
    };
    Some(SpotifyUri::Local {
        artist: field(StandardTagKey::Artist),
        album_title: field(StandardTagKey::Album),
        track_title: field(StandardTagKey::TrackTitle),
        duration,
    })
}

struct Gain(Arc<AtomicU32>);
impl VolumeGetter for Gain {
    fn attenuation_factor(&self) -> f64 {
        self.0.load(Ordering::Relaxed) as f64 / 100.
    }
}

pub struct Native {
    pub player: Arc<Player>,
    pub events: PlayerEventChannel,
    pub paused: bool,
    gain: Arc<AtomicU32>,
    _directory: tempfile::TempDir,
}

impl Native {
    pub fn open(session: Session, path: &Path, level: f32) -> Result<Self> {
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(extension.as_str(), "mp3" | "flac") {
            return Err("Formato sem índice local".into());
        }
        // Only index the file chosen by the user, never its entire parent tree.
        let directory = tempfile::tempdir()?;
        let indexed = directory.path().join(format!("track.{extension}"));
        let uri = if let Some(uri) = local_uri(path, &extension) {
            std::fs::hard_link(path, &indexed)?;
            uri
        } else if extension == "mp3" && path.metadata()?.len() <= 32 * 1024 * 1024 {
            // Untagged MP3s are skipped by Librespot. Add a minimal ID3v2.3 title
            // only to a private temporary copy, never to the selected file.
            use std::io::Write;
            let mut copy = File::create(&indexed)?;
            copy.write_all(b"ID3\x03\0\0\0\0\0\x10TIT2\0\0\0\x06\0\0\0Local")?;
            std::io::copy(&mut File::open(path)?, &mut copy)?;
            drop(copy);
            local_uri(&indexed, &extension).ok_or("Sem metadados locais")?
        } else {
            return Err("Arquivo sem índice compatível".into());
        };
        let config = PlayerConfig {
            local_file_directories: vec![directory.path().to_owned()],
            position_update_interval: Some(Duration::from_millis(300)),
            ..Default::default()
        };
        let build = audio_backend::find(Some("rodio".into())).ok_or("Rodio indisponível")?;
        let gain = Arc::new(AtomicU32::new(level as u32));
        let player = Player::new(config, session, Box::new(Gain(gain.clone())), move || {
            build(None, AudioFormat::F32)
        });
        let events = player.get_player_event_channel();
        player.load(uri, true, 0);
        Ok(Self {
            player,
            events,
            paused: false,
            gain,
            _directory: directory,
        })
    }
    pub fn volume(&self, level: f32) {
        self.gain.store(level as u32, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use librespot_playback::player::PlayerEvent;

    #[test]
    #[ignore = "usa sessão salva, saída de áudio e FEATHER_TEST_AUDIO"]
    fn native_transport() -> Result<()> {
        let connection = crate::session::connect(false)?.ok_or("Sem sessão")?;
        let path = std::env::var_os("FEATHER_TEST_AUDIO").unwrap();
        let mut native = Native::open(connection.session.clone(), Path::new(&path), 0.)?;
        let deadline = std::time::Instant::now() + Duration::from_secs(18);
        let mut stage = 0;
        while std::time::Instant::now() < deadline {
            match (stage, native.events.try_recv()) {
                (0, Ok(PlayerEvent::Playing { .. })) => {
                    native.player.pause();
                    stage = 1;
                }
                (1, Ok(PlayerEvent::Paused { .. })) => {
                    native.player.play();
                    stage = 2;
                }
                (2, Ok(PlayerEvent::Playing { .. })) => stage = 3,
                (3, Ok(PlayerEvent::PositionChanged { position_ms, .. })) if position_ms > 0 => {
                    native.player.stop();
                    stage = 4;
                }
                (4, Ok(PlayerEvent::Stopped { .. })) => return Ok(()),
                (_, Ok(PlayerEvent::Unavailable { .. })) => {
                    return Err("Arquivo indisponível".into());
                }
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        Err(format!("Sem evento na etapa {stage}").into())
    }
}
