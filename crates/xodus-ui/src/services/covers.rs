use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

// WIP, BellezaEmporium 2026.
// Part of the Xodus UI & the Xodus Game Launcher, for Linux & macOS.

// Loads cover art in the background and caches it as GPU textures.
//
// A cover source is an `https://` / `http://` URL, a protocol-relative URL
// (`//store-images.s-microsoft.com/...`, as DisplayCatalog returns them), a
// `file://` URL or a plain file path. Fetching and decoding happen on worker
// threads; only the texture upload runs on the UI thread, in `poll`.

const WORKERS: usize = 4;
/// Covers are downscaled to this width before upload to keep texture memory low.
const MAX_COVER_WIDTH: u32 = 480;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

enum CoverState {
    Loading,
    Ready(TextureHandle),
    Failed(String),
}

/// What to draw for a cover source right now.
pub(crate) enum Cover<'a> {
    Loading,
    Ready(&'a TextureHandle),
    Failed(&'a str),
}

type LoadResult = (String, Result<ColorImage, String>);

pub(crate) struct CoverLoader {
    ctx: egui::Context,
    states: HashMap<String, CoverState>,
    requests: mpsc::Sender<String>,
    results: mpsc::Receiver<LoadResult>,
}

impl CoverLoader {
    pub(crate) fn new(ctx: egui::Context) -> Self {
        let (request_sender, request_receiver) = mpsc::channel::<String>();
        let (result_sender, result_receiver) = mpsc::channel::<LoadResult>();
        let request_receiver = Arc::new(Mutex::new(request_receiver));

        for _ in 0..WORKERS {
            let requests = Arc::clone(&request_receiver);
            let results = result_sender.clone();
            let ctx = ctx.clone();
            thread::spawn(move || worker(requests, results, ctx));
        }

        Self {
            ctx,
            states: HashMap::new(),
            requests: request_sender,
            results: result_receiver,
        }
    }

    /// Uploads covers that finished loading. Call once per frame.
    pub(crate) fn poll(&mut self) {
        while let Ok((source, result)) = self.results.try_recv() {
            let state = match result {
                Ok(image) => CoverState::Ready(self.ctx.load_texture(
                    format!("cover:{source}"),
                    image,
                    TextureOptions::LINEAR,
                )),
                Err(error) => CoverState::Failed(error),
            };
            self.states.insert(source, state);
        }
    }

    /// Returns the cover for `source`, starting the download the first time it is asked for.
    pub(crate) fn get(&mut self, source: &str) -> Cover<'_> {
        if !self.states.contains_key(source) {
            self.states.insert(source.to_owned(), CoverState::Loading);
            let _ = self.requests.send(source.to_owned());
        }
        match &self.states[source] {
            CoverState::Loading => Cover::Loading,
            CoverState::Ready(texture) => Cover::Ready(texture),
            CoverState::Failed(error) => Cover::Failed(error),
        }
    }
}

fn worker(
    requests: Arc<Mutex<mpsc::Receiver<String>>>,
    results: mpsc::Sender<LoadResult>,
    ctx: egui::Context,
) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let client = reqwest::Client::builder()
        .user_agent(format!("xodus-ui/{}", env!("CARGO_PKG_VERSION")))
        .timeout(REQUEST_TIMEOUT)
        .build();

    loop {
        let source = match requests.lock().map(|receiver| receiver.recv()) {
            Ok(Ok(source)) => source,
            // The loader was dropped, or another worker panicked while holding the lock.
            _ => return,
        };

        let result = match (&runtime, &client) {
            (Ok(runtime), Ok(client)) => {
                load_bytes(runtime, client, &source).and_then(|bytes| decode(&bytes))
            }
            _ => Err("could not start the image loader".to_owned()),
        };
        if results.send((source, result)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn load_bytes(
    runtime: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    source: &str,
) -> Result<Vec<u8>, String> {
    let url = match source.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => source.to_owned(),
    };

    if url.starts_with("http://") || url.starts_with("https://") {
        runtime.block_on(async {
            let response = client.get(&url).send().await?.error_for_status()?;
            Ok::<_, reqwest::Error>(response.bytes().await?.to_vec())
        })
        .map_err(|error| error.to_string())
    } else {
        let path = source.strip_prefix("file://").unwrap_or(source);
        std::fs::read(path).map_err(|error| format!("{path}: {error}"))
    }
}

fn decode(bytes: &[u8]) -> Result<ColorImage, String> {
    let mut image = image::load_from_memory(bytes).map_err(|error| error.to_string())?;
    if image.width() > MAX_COVER_WIDTH {
        image = image.resize(
            MAX_COVER_WIDTH,
            MAX_COVER_WIDTH * 4,
            image::imageops::FilterType::Triangle,
        );
    }
    let rgba = image.to_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}
