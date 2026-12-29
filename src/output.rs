//! One SRT output. It has its own small pipeline fed with MPEG-TS, so an unreachable or failing
//! destination only affects itself.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

use crate::config::OutputConfig;
use crate::gst_util;

const RETRY_MIN: Duration = Duration::from_secs(1);
/// A destination that keeps failing is tried (and logged) this seldom at most.
const RETRY_MAX: Duration = Duration::from_secs(10);

pub struct Output {
    pub name: String,
    source: Arc<Mutex<Option<gst_app::AppSrc>>>,
    sink: Arc<Mutex<Option<gst::Element>>>,
    running: Arc<AtomicBool>,
    bytes: Arc<AtomicU64>,
    restarts: Arc<AtomicU64>,
}

fn build(cfg: &OutputConfig) -> Result<(gst::Pipeline, gst_app::AppSrc, gst::Element)> {
    let pipeline = gst_util::launch(
        "appsrc name=in format=time is-live=true do-timestamp=true max-buffers=2000 leaky-type=downstream \
         caps=video/mpegts,systemstream=true,packetsize=188 ! srtsink name=out sync=false async=false wait-for-connection=false",
    )?;
    let sink = gst_util::by_name(&pipeline, "out")?;
    sink.set_property("uri", &cfg.url);
    let source = gst_util::by_name(&pipeline, "in")?
        .downcast::<gst_app::AppSrc>()
        .map_err(|_| anyhow::anyhow!("not an appsrc"))?;
    Ok((pipeline, source, sink))
}

impl Output {
    pub fn start(cfg: OutputConfig) -> Result<Self> {
        let output = Self {
            name: cfg.name.clone(),
            source: Arc::default(),
            sink: Arc::default(),
            running: Arc::default(),
            bytes: Arc::default(),
            restarts: Arc::default(),
        };
        let (source, sink, running, restarts) = (
            output.source.clone(),
            output.sink.clone(),
            output.running.clone(),
            output.restarts.clone(),
        );
        std::thread::Builder::new().name(cfg.name.clone()).spawn(move || {
            let mut retry = RETRY_MIN;
            loop {
            let started = Instant::now();
            match build(&cfg) {
                Ok((pipeline, appsrc, srtsink)) => {
                    if pipeline.set_state(gst::State::Playing).is_ok() {
                        *source.lock().unwrap() = Some(appsrc);
                        *sink.lock().unwrap() = Some(srtsink);
                        running.store(true, Ordering::Relaxed);
                        if let Some(bus) = pipeline.bus() {
                            if let Some(msg) = bus.timed_pop_filtered(gst::ClockTime::NONE, &[gst::MessageType::Error, gst::MessageType::Eos]) {
                                if let gst::MessageView::Error(e) = msg.view() {
                                    tracing::warn!(output = %cfg.name, error = %gst_util::redact(&e.error().to_string()), "output failed, retrying");
                                }
                            }
                        }
                    } else {
                        tracing::warn!(output = %cfg.name, "output cannot start, retrying");
                    }
                    running.store(false, Ordering::Relaxed);
                    *source.lock().unwrap() = None;
                    *sink.lock().unwrap() = None;
                    let _ = pipeline.set_state(gst::State::Null);
                }
                Err(e) => tracing::error!(output = %cfg.name, error = %gst_util::redact(&e.to_string()), "cannot build output"),
            }
            restarts.fetch_add(1, Ordering::Relaxed);
            // An output that worked for a while is retried at once again.
            if started.elapsed() > RETRY_MAX {
                retry = RETRY_MIN;
            }
            std::thread::sleep(retry);
            retry = (retry * 2).min(RETRY_MAX);
        }})?;
        Ok(output)
    }

    /// Never blocks. Data is dropped while the output is down.
    pub fn send(&self, mut buffer: gst::Buffer) {
        let source = self.source.lock().unwrap().clone();
        if let Some(source) = source {
            self.bytes
                .fetch_add(buffer.size() as u64, Ordering::Relaxed);
            {
                let buffer = buffer.make_mut();
                buffer.set_pts(gst::ClockTime::NONE);
                buffer.set_dts(gst::ClockTime::NONE);
            }
            let _ = source.push_buffer(buffer);
        }
    }

    pub fn status(&self) -> serde_json::Value {
        let sink = self.sink.lock().unwrap().clone();
        // SRT's own counter: stays at zero while nobody receives.
        let sent = sink
            .map(|s| s.property::<gst::Structure>("stats"))
            .and_then(|s| s.get::<u64>("bytes-sent-total").ok())
            .unwrap_or(0);
        serde_json::json!({
            "name": self.name,
            "running": self.running.load(Ordering::Relaxed),
            "bytesQueued": self.bytes.load(Ordering::Relaxed),
            "srtBytesSent": sent,
            "restarts": self.restarts.load(Ordering::Relaxed),
        })
    }
}
