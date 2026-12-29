//! The graphics layer. HTML is rendered in a child process (`graphics-host`), so that a crash in
//! the browser engine cannot take the video down. Frames come back over shared memory (unixfd).

use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use serde::Serialize;
use tokio::sync::watch;

use crate::config::{Config, GraphicsSource};
use crate::gst_util;
use crate::program::Program;

const RETRY: Duration = Duration::from_secs(2);

/// What the renderer should be showing. The host page follows this, so a restarted renderer
/// restores the graphic by itself.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub revision: u64,
    /// Changes when a graphic is (re)loaded.
    pub load_id: u64,
    pub manifest: Option<String>,
    pub data: serde_json::Value,
    pub playing: bool,
}

#[derive(Clone)]
pub struct Control(watch::Sender<State>);

impl Control {
    pub fn new() -> Self {
        Self(watch::Sender::new(State::default()))
    }

    pub fn subscribe(&self) -> watch::Receiver<State> {
        self.0.subscribe()
    }

    pub fn state(&self) -> State {
        self.0.borrow().clone()
    }

    fn change(&self, f: impl FnOnce(&mut State)) {
        self.0.send_modify(|s| {
            f(s);
            s.revision += 1;
        });
    }

    pub fn load(&self, manifest: String, data: serde_json::Value) {
        self.change(|s| {
            s.load_id += 1;
            s.manifest = Some(manifest);
            s.data = data;
            s.playing = true;
        });
    }

    pub fn update(&self, data: serde_json::Value) {
        self.change(|s| s.data = data);
    }

    pub fn set_playing(&self, playing: bool) {
        self.change(|s| s.playing = playing);
    }

    pub fn clear(&self) {
        self.change(|s| {
            s.manifest = None;
            s.data = serde_json::json!({});
            s.playing = false;
        });
    }
}

#[derive(Default)]
pub struct Stats {
    pub running: AtomicBool,
    pub frames: AtomicU64,
    pub restarts: AtomicU64,
}

/// Turns a template name or an allowed absolute URL into the manifest address the renderer loads.
pub fn resolve_manifest(cfg: &Config, template: &str) -> Result<String> {
    if template.starts_with("http://") || template.starts_with("https://") {
        let allowed = cfg.allowed_template_origins.iter().any(|origin| {
            template
                .strip_prefix(origin.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        });
        anyhow::ensure!(
            allowed,
            "the template origin is not in GRAPHICS_ALLOWED_ORIGINS"
        );
        return Ok(template.to_string());
    }
    let valid = !template.is_empty()
        && template
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    anyhow::ensure!(valid, "invalid template name");
    let path = format!("templates/{template}/{template}.ograf.json");
    anyhow::ensure!(
        std::path::Path::new(&cfg.web_dir).join(&path).is_file(),
        "unknown template"
    );
    Ok(path)
}

fn renderer_may_see(name: &str) -> bool {
    const NAMES: [&str; 8] = [
        "PATH",
        "HOME",
        "DISPLAY",
        "TMPDIR",
        "LANG",
        "LD_LIBRARY_PATH",
        "XDG_RUNTIME_DIR",
        "RUST_LOG",
    ];
    NAMES.contains(&name) || name.starts_with("GST_")
}

fn socket_path() -> String {
    std::env::temp_dir()
        .join(format!("od-gfx-{}.sock", std::process::id()))
        .to_string_lossy()
        .into_owned()
}

/// Entry point of the child process.
pub fn run_host(
    source: &str,
    socket: &str,
    url: &str,
    width: u32,
    height: u32,
    fps: u32,
) -> Result<()> {
    let caps = format!("video/x-raw,format=BGRA,width={width},height={height}");
    let src = match source {
        "test" => format!("videotestsrc is-live=true pattern=solid-color foreground-color=0x80ff0000 ! {caps},framerate=2/1"),
        _ => format!("cefsrc name=cef do-timestamp=true ! {caps},framerate=0/1"),
    };
    let pipeline = gst_util::launch(&format!(
        "{src} ! unixfdsink name=out sync=false async=false"
    ))?;
    gst_util::by_name(&pipeline, "out")?.set_property("socket-path", socket);
    if let Some(cef) = pipeline.by_name("cef") {
        cef.set_property("url", url);
        gst_util::set_if_supported(&cef, "max-video-framerate", &format!("{fps}/1"));
    }
    pipeline.set_state(gst::State::Playing)?;
    // stdin closes when the parent goes away, however it died.
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });
    let bus = pipeline.bus().ok_or_else(|| anyhow::anyhow!("no bus"))?;
    let msg = bus.timed_pop_filtered(
        gst::ClockTime::NONE,
        &[gst::MessageType::Error, gst::MessageType::Eos],
    );
    if let Some(gst::MessageView::Error(e)) = msg.as_ref().map(|m| m.view()) {
        anyhow::bail!("{} ({:?})", e.error(), e.debug());
    }
    anyhow::bail!("graphics renderer stopped")
}

fn receiver(
    socket: &str,
    program: Arc<Program>,
    stats: Arc<Stats>,
    active: Arc<Mutex<bool>>,
) -> Result<gst::Pipeline> {
    let pipeline = gst_util::launch(
        "unixfdsrc name=in ! appsink name=frames sync=false max-buffers=2 drop=true",
    )?;
    gst_util::by_name(&pipeline, "in")?.set_property("socket-path", socket);
    let sink = gst_util::by_name(&pipeline, "frames")?
        .downcast::<gst_app::AppSink>()
        .map_err(|_| anyhow::anyhow!("not an appsink"))?;
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                if let (Some(buffer), Some(caps)) = (sample.buffer_owned(), sample.caps()) {
                    let active = active.lock().unwrap();
                    if *active {
                        program.push_graphics(buffer, &caps.to_owned());
                        stats.frames.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    Ok(pipeline)
}

/// Runs the renderer until it fails, then clears the layer.
async fn run_once(cfg: &Config, program: &Arc<Program>, stats: &Arc<Stats>) -> Result<()> {
    let socket = socket_path();
    let _ = std::fs::remove_file(&socket);
    let source = if cfg.graphics == GraphicsSource::Test {
        "test"
    } else {
        "cef"
    };
    let url = format!(
        "http://127.0.0.1:{}/host.html?fps={}",
        cfg.renderer_port, cfg.fps
    );
    let mut child = tokio::process::Command::new(std::env::current_exe()?)
        .arg("graphics-host")
        .args([source, &socket, &url])
        .args([
            cfg.size.width.to_string(),
            cfg.size.height.to_string(),
            cfg.fps.to_string(),
        ])
        // Allow list: the renderer gets none of the service's configuration or secrets.
        .env_clear()
        .envs(std::env::vars_os().filter(|(name, _)| name.to_str().is_some_and(renderer_may_see)))
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;

    for _ in 0..300 {
        if std::path::Path::new(&socket).exists() || child.try_wait()?.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    anyhow::ensure!(
        std::path::Path::new(&socket).exists(),
        "renderer did not start"
    );

    let active = Arc::new(Mutex::new(true));
    let pipeline = receiver(&socket, program.clone(), stats.clone(), active.clone())?;
    let result = async {
        pipeline.set_state(gst::State::Playing)?;
        stats.running.store(true, Ordering::Relaxed);
        let bus = pipeline.bus().ok_or_else(|| anyhow::anyhow!("no bus"))?;
        loop {
            if let Some(status) = child.try_wait()? {
                anyhow::bail!("renderer exited: {status}");
            }
            if bus
                .pop_filtered(&[gst::MessageType::Error, gst::MessageType::Eos])
                .is_some()
            {
                anyhow::bail!("lost the connection to the renderer");
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    .await;
    *active.lock().unwrap() = false;
    stats.running.store(false, Ordering::Relaxed);
    program.clear_graphics();
    let _ = pipeline.set_state(gst::State::Null);
    let _ = child.kill().await;
    let _ = std::fs::remove_file(&socket);
    result
}

pub fn spawn(cfg: Arc<Config>, program: Arc<Program>) -> Arc<Stats> {
    let stats = Arc::new(Stats::default());
    if cfg.graphics != GraphicsSource::Off {
        let shared = stats.clone();
        tokio::spawn(async move {
            loop {
                if let Err(e) = run_once(&cfg, &program, &shared).await {
                    tracing::warn!(error = %e, "graphics layer failed, showing clean video and retrying");
                }
                shared.restarts.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(RETRY).await;
            }
        });
    }
    stats
}
