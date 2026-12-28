//! Play a short local excerpt without a Spotify session.
use librespot_playback::{
    SAMPLES_PER_SECOND, audio_backend,
    config::AudioFormat,
    convert::Converter,
    decoder::{AudioDecoder, AudioPacket, SymphoniaDecoder},
};
use std::{env, error::Error, fs::File, path::PathBuf, time::Instant};
use symphonia::core::probe::Hint;

fn main() -> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(
        env::args_os()
            .nth(1)
            .ok_or("Informe o caminho da música.")?,
    );
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }
    let mut decoder = SymphoniaDecoder::new(File::open(path)?, hint)?;
    let build = audio_backend::find(Some("rodio".into())).ok_or("Rodio indisponível")?;
    let mut sink = build(None, AudioFormat::F32);
    let mut converter = Converter::new(None);
    let rate = SAMPLES_PER_SECOND as usize;
    let limit = 15 * rate;
    let mut count = 0;
    let mut peak = 0.0_f64;
    let start = Instant::now();
    sink.start()?;
    while count < limit {
        let Some((_, AudioPacket::Samples(mut samples))) = decoder.next_packet()? else {
            break;
        };
        samples.truncate(limit - count);
        for sample in &mut samples {
            let fade = count.min(limit - count) as f64 / (rate as f64 * 0.1);
            *sample *= 0.25 * fade.min(1.0);
            peak = peak.max(sample.abs());
            count += 1;
        }
        sink.write(AudioPacket::Samples(samples), &mut converter)?;
    }
    sink.stop()?;
    println!(
        "Áudio: {:.2} s | tempo real: {:.2} s | pico: {:.5}",
        count as f64 / rate as f64,
        start.elapsed().as_secs_f64(),
        peak
    );
    if peak == 0.0 {
        return Err("Trecho sem sinal de áudio.".into());
    }
    Ok(())
}
