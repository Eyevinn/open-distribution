//! Small GStreamer helpers.

use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use gstreamer as gst;
use gstreamer::prelude::*;

pub fn launch(description: &str) -> Result<gst::Pipeline> {
    // The description never contains URLs or other secrets; those are set as properties.
    gst::parse::launch(description)
        .with_context(|| format!("cannot build pipeline: {description}"))?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow::anyhow!("not a pipeline"))
}

pub fn by_name(pipeline: &gst::Pipeline, name: &str) -> Result<gst::Element> {
    pipeline
        .by_name(name)
        .with_context(|| format!("element {name} missing"))
}

/// Set a property from its string form, if the element has it and accepts the value. Used for
/// encoder properties whose names differ between GStreamer versions.
pub fn set_if_supported(element: &gst::Element, name: &str, value: &str) {
    let Some(pspec) = element.find_property(name) else {
        tracing::debug!(property = name, "property not supported");
        return;
    };
    match gst::glib::Value::deserialize_with_pspec(value, &pspec) {
        Ok(v) => element.set_property_from_value(name, &v),
        Err(_) => tracing::debug!(property = name, value, "value not supported"),
    }
}

/// Removes anything that looks like a URL query (passphrase, streamid) from a message.
pub fn redact(message: &str) -> String {
    message
        .split_whitespace()
        .map(|word| {
            if word.contains("://") || word.contains("passphrase") || word.contains("streamid") {
                "<redacted>"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Shares GStreamer contexts (the CUDA context) between pipelines, so that GPU buffers can cross
/// from the input pipeline to the program pipeline without a copy.
#[derive(Clone, Default)]
pub struct SharedContext(Arc<Mutex<Vec<gst::Context>>>);

impl SharedContext {
    pub fn attach(&self, pipeline: &gst::Pipeline) {
        let store = self.0.clone();
        let Some(bus) = pipeline.bus() else { return };
        bus.set_sync_handler(move |_, msg| {
            match msg.view() {
                gst::MessageView::HaveContext(have) => {
                    let context = have.context();
                    if context.context_type().starts_with("gst.cuda") {
                        let mut store = store.lock().unwrap();
                        if !store
                            .iter()
                            .any(|c| c.context_type() == context.context_type())
                        {
                            store.push(context);
                        }
                    }
                }
                gst::MessageView::NeedContext(need) => {
                    let found = store
                        .lock()
                        .unwrap()
                        .iter()
                        .find(|c| c.context_type() == need.context_type())
                        .cloned();
                    if let (Some(context), Some(element)) = (
                        found,
                        msg.src().and_then(|s| s.downcast_ref::<gst::Element>()),
                    ) {
                        element.set_context(&context);
                    }
                }
                _ => {}
            }
            gst::BusSyncReply::Pass
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn redacts_urls() {
        let out = super::redact("failed to connect to srt://h:1?passphrase=secretsecret now");
        assert_eq!(out, "failed to connect to <redacted> now");
    }
}
