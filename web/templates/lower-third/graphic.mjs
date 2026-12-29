// A lower third that animates in and out. Still while on air, so it costs no rendering.
export default class LowerThird extends HTMLElement {
  async load({ data }) {
    this.innerHTML = `
      <div style="position:absolute;left:6%;bottom:9%;font-family:'DejaVu Sans',Arial,sans-serif;color:#fff;
                  border-left:0.6vw solid #e4002b;background:rgba(12,16,24,0.85);padding:1.4vh 2vw;
                  opacity:0;transform:translateX(-4vw);transition:opacity .4s ease,transform .4s ease">
        <div data-title style="font-size:4.4vh;font-weight:700"></div>
        <div data-subtitle style="font-size:2.8vh;opacity:.8"></div>
      </div>`;
    this.box = this.firstElementChild;
    this.apply(data);
    return { statusCode: 200 };
  }
  apply(data = {}) {
    this.querySelector("[data-title]").textContent = data.title ?? "";
    this.querySelector("[data-subtitle]").textContent = data.subtitle ?? "";
  }
  animate_(visible) {
    void this.box.offsetWidth;
    this.box.style.opacity = visible ? "1" : "0";
    this.box.style.transform = visible ? "translateX(0)" : "translateX(-4vw)";
    return new Promise((resolve) => setTimeout(resolve, 400));
  }
  async playAction() { await this.animate_(true); return { statusCode: 200, currentStep: 0 }; }
  async stopAction() { await this.animate_(false); return { statusCode: 200 }; }
  async updateAction({ data }) { this.apply(data); return { statusCode: 200 }; }
  async customAction() { return { statusCode: 404 }; }
  async dispose() { this.innerHTML = ""; return { statusCode: 200 }; }
}
