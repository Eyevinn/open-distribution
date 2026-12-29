// Minimal OGraf renderer. Follows the graphics state from /state (long poll).
const layer = document.getElementById("layer");
const fps = Number(new URLSearchParams(location.search).get("fps") ?? 50);
const tags = new Map(); // module URL -> custom element name
let current = null;     // { loadId, el, data, playing }

async function remove() {
  const old = current;
  current = null;
  layer.replaceChildren();
  try { await old?.el.dispose?.({}); } catch (err) { console.error("ograf dispose:", err); }
}

async function create(state) {
  const manifestUrl = new URL(state.manifest, location.href);
  const manifest = await (await fetch(manifestUrl, { redirect: "error" })).json();
  const module = new URL(manifest.main, manifestUrl);
  // The allow list is checked against the manifest, so its code must come from the same origin.
  if (module.origin !== manifestUrl.origin) throw new Error("template code must have the manifest's origin");
  const moduleUrl = module.href;
  if (!tags.has(moduleUrl)) {
    const { default: Graphic } = await import(moduleUrl);
    const tag = `ograf-graphic-${tags.size}`;
    customElements.define(tag, Graphic);
    tags.set(moduleUrl, tag);
  }
  const el = document.createElement(tags.get(moduleUrl));
  layer.append(el);
  current = { loadId: state.loadId, el, data: JSON.stringify(state.data), playing: false };
  await el.load({
    data: state.data,
    renderType: "realtime",
    renderCharacteristics: { resolution: { width: innerWidth, height: innerHeight }, frameRate: fps },
  });
}

async function apply(state) {
  if (!state.manifest) return remove();
  if (current?.loadId !== state.loadId) {
    await remove();
    await create(state);
  }
  const data = JSON.stringify(state.data);
  if (current.data !== data) {
    await current.el.updateAction({ data: state.data });
    current.data = data;
  }
  if (current.playing !== state.playing) {
    await (state.playing ? current.el.playAction({}) : current.el.stopAction({}));
    current.playing = state.playing;
  }
}

let revision = null;
for (;;) {
  let state;
  try {
    const res = await fetch(revision === null ? "/state" : `/state?since=${revision}`);
    state = await res.json();
  } catch {
    await new Promise((r) => setTimeout(r, 1000));
    continue;
  }
  if (state.revision === revision) continue;
  revision = state.revision;
  try {
    await apply(state);
    console.log("ograf: applied revision", revision);
  } catch (err) {
    // A broken template must leave the layer fully transparent.
    console.error("ograf:", err);
    await remove();
  }
}
