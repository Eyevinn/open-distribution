// Test graphic with known pixel values for checking alpha, plus an optional
// endless animation for measuring the cost of a moving layer.
export default class TestLowerThird extends HTMLElement {
  async load({ data }) {
    this.data = { name: "Open Distribution", animate: false, ...data };
    this.innerHTML = `
      <div style="position:absolute;left:100px;top:100px;width:200px;height:100px;background:rgb(255,0,0)"></div>
      <div style="position:absolute;left:400px;top:100px;width:200px;height:100px;background:rgba(255,0,0,0.5)"></div>
      <div style="position:absolute;left:100px;top:850px;padding:20px 40px;background:rgba(10,20,40,0.85);
                  color:#fff;font:bold 56px sans-serif"></div>
      <div style="position:absolute;left:1700px;top:80px;width:120px;height:120px;border-radius:50%;
                  border:12px solid #34c5f0;border-top-color:transparent"></div>`;
    this.children[2].textContent = this.data.name;
  }
  async playAction() {
    if (this.data.animate) {
      this.children[3].animate([{ transform: "rotate(0deg)" }, { transform: "rotate(360deg)" }],
        { duration: 2000, iterations: Infinity });
    }
    if (this.data.animate === "full") {
      // Worst case: a translucent layer over the whole frame that changes every frame.
      const veil = this.appendChild(document.createElement("div"));
      veil.style.cssText = "position:fixed;inset:0;z-index:-1";
      veil.animate([{ background: "rgba(0,0,255,0.1)" }, { background: "rgba(0,255,0,0.1)" }],
        { duration: 2000, iterations: Infinity });
    }
    return { currentStep: 0 };
  }
  async updateAction({ data }) {
    Object.assign(this.data, data);
    this.children[2].textContent = this.data.name;
  }
  async stopAction() { this.replaceChildren(); }
  async customAction() {}
  async dispose() { this.replaceChildren(); }
}
