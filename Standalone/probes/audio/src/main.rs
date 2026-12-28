//! Offline smoke test for the native sink. No Spotify session or credentials.
use librespot_playback::{
    NUM_CHANNELS, SAMPLE_RATE, SAMPLES_PER_SECOND, audio_backend, config::AudioFormat,
    convert::Converter, decoder::AudioPacket,
};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let build = audio_backend::find(Some("rodio".into())).ok_or("Rodio indisponível")?;
    let mut sink = build(None, AudioFormat::F32);
    let mut converter = Converter::new(None);
    for cycle in 1..=2 {
        let started = Instant::now();
        sink.start()?;
        let silence = vec![0.0; SAMPLES_PER_SECOND as usize / 4];
        sink.write(AudioPacket::Samples(silence), &mut converter)?;
        sink.stop()?;
        println!(
            "Rodio | ciclo {cycle} | {SAMPLE_RATE} Hz | {NUM_CHANNELS} canais | 250 ms de silêncio | {} ms decorridos",
            started.elapsed().as_millis()
        );
    }
    Ok(())
}
