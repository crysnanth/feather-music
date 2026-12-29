//! Capas baixadas só quando aparecem na tela, já no tamanho final e em número limitado.
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const KEPT: usize = 160;
const WAITING: usize = 40;
type Pixels = SharedPixelBuffer<Rgba8Pixel>;
type Key = (String, u32);

#[derive(Default)]
struct Queue {
    waiting: Vec<Key>,
    loading: Vec<Key>,
}

pub struct Covers {
    ready: RefCell<HashMap<Key, (Option<Image>, u64)>>,
    clock: Cell<u64>,
    queue: Arc<(Mutex<Queue>, Condvar)>,
}

impl Covers {
    /// `done` roda na thread que baixou a capa.
    pub fn new(done: impl Fn(Key, Option<Pixels>) + Send + Clone + 'static) -> Self {
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .into();
        for _ in 0..3 {
            let (queue, agent, done) = (queue.clone(), agent.clone(), done.clone());
            std::thread::spawn(move || {
                loop {
                    let key = {
                        let mut state = queue.0.lock().unwrap();
                        loop {
                            // A capa pedida por último é a que está na tela agora.
                            if let Some(key) = state.waiting.pop() {
                                state.loading.push(key.clone());
                                break key;
                            }
                            state = queue.1.wait(state).unwrap();
                        }
                    };
                    let pixels = fetch(&agent, &key.0, key.1);
                    queue.0.lock().unwrap().loading.retain(|item| *item != key);
                    done(key, pixels);
                }
            });
        }
        Self {
            ready: RefCell::default(),
            clock: Cell::new(0),
            queue,
        }
    }

    pub fn get(&self, url: &str, size: u32) -> Option<Image> {
        let key = (url.to_owned(), size);
        self.clock.set(self.clock.get() + 1);
        if let Some((image, used)) = self.ready.borrow_mut().get_mut(&key) {
            *used = self.clock.get();
            return image.clone();
        }
        let mut state = self.queue.0.lock().unwrap();
        if !state.loading.contains(&key) {
            state.waiting.retain(|item| *item != key);
            if state.waiting.len() >= WAITING {
                state.waiting.remove(0);
            }
            state.waiting.push(key);
            self.queue.1.notify_one();
        }
        None
    }

    pub fn insert(&self, key: Key, pixels: Option<Pixels>) {
        let mut ready = self.ready.borrow_mut();
        if ready.len() >= KEPT
            && let Some(old) = ready
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(key, _)| key.clone())
        {
            ready.remove(&old);
        }
        // Uma falha também é guardada, para não repetir o pedido a cada desenho.
        ready.insert(key, (pixels.map(Image::from_rgba8), self.clock.get()));
    }
}

fn fetch(agent: &ureq::Agent, url: &str, size: u32) -> Option<Pixels> {
    #[cfg(feature = "demo")]
    if let Some(color) = url.strip_prefix("demo:") {
        let color = color.parse::<u32>().ok()?;
        let cover = image::RgbaImage::from_fn(64, 64, |x, y| {
            let inside = (x as i32 - 32).pow(2) + (y as i32 - 32).pow(2) < 400;
            let color = if inside { color.rotate_left(9) } else { color };
            image::Rgba([
                color as u8 | 64,
                (color >> 8) as u8 | 64,
                (color >> 16) as u8,
                255,
            ])
        });
        return Some(shape(cover.into(), size));
    }
    match download(agent, url) {
        Ok(cover) => Some(shape(cover, size)),
        Err(e) => {
            eprintln!("Capa indisponível ({url}): {e}");
            None
        }
    }
}

fn download(agent: &ureq::Agent, url: &str) -> crate::Result<image::DynamicImage> {
    // Sem Accept, o servidor escolhe o formato.
    let mut response = agent
        .get(url)
        .header("Accept", "image/jpeg,image/png,image/webp")
        .call()?;
    let mut data = Vec::new();
    let mut body = response.body_mut().as_reader().take(8 << 20);
    body.read_to_end(&mut data)?;
    image::load_from_memory(&data).map_err(|e| {
        let start = &data[..data.len().min(12)];
        format!("{e}, {} bytes, início {start:02x?}", data.len()).into()
    })
}

/// Reduz a capa e arredonda os cantos, o que o desenho por software não faz com imagens.
fn shape(cover: image::DynamicImage, size: u32) -> Pixels {
    let mut cover = cover
        .resize_to_fill(size, size, image::imageops::FilterType::Triangle)
        .into_rgba8();
    let radius = size as f32 / 10.0;
    for (x, y, pixel) in cover.enumerate_pixels_mut() {
        let edge = |at: u32| {
            let at = at as f32 + 0.5;
            (radius - at).max(at - (size as f32 - radius)).max(0.0)
        };
        let cut = (radius + 0.5 - edge(x).hypot(edge(y))).clamp(0.0, 1.0);
        pixel.0[3] = (f32::from(pixel.0[3]) * cut) as u8;
    }
    Pixels::clone_from_slice(cover.as_raw(), size, size)
}

#[test]
fn corners_are_round() {
    let cover =
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(64, 30, image::Rgb([9; 3])));
    let pixels = shape(cover, 40);
    assert_eq!((pixels.width(), pixels.height()), (40, 40));
    let alpha = |x: usize, y: usize| pixels.as_slice()[y * 40 + x].a;
    assert_eq!((alpha(0, 0), alpha(39, 39)), (0, 0));
    assert_eq!((alpha(20, 0), alpha(20, 20)), (255, 255));
}
