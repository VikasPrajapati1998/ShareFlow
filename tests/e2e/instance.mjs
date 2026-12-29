// Starts one real copy of ShareFlow on Windows and operates its interface through the WebView2
// debugging port. Files are added with the same event a real drag and drop produces, because
// system dialogs cannot be scripted.
import { spawn, execFileSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";

export const pause = (ms) => new Promise((done) => setTimeout(done, ms));

export class Instance {
  /** `work` is a temporary folder for the data of all copies. */
  constructor({ name, port, exe, work, shots }) {
    this.exe = exe;
    this.shots = shots;
    this.problems = [];
    this.name = name;
    this.port = port;
    this.home = path.join(work, name);
    this.downloads = path.join(this.home, "downloads");
    fs.mkdirSync(this.downloads, { recursive: true });
  }

  async start() {
    this.process = spawn(this.exe, [], {
      env: {
        ...process.env,
        SHAREFLOW_DATA_DIR: path.join(this.home, "data"),
        WEBVIEW2_USER_DATA_FOLDER: path.join(this.home, "webview"),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${this.port}`,
      },
      stdio: "ignore",
    });
    const target = await this.poll("the debugging port", async () => {
      const list = await fetch(`http://127.0.0.1:${this.port}/json`).then((r) => r.json()).catch(() => []);
      return list.find((t) => t.type === "page");
    });
    this.socket = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((open, fail) => {
      this.socket.onopen = open;
      this.socket.onerror = fail;
    });
    this.replies = new Map();
    this.sent = 0;
    this.socket.onmessage = ({ data }) => {
      const message = JSON.parse(data);
      if (message.method === "Runtime.exceptionThrown") {
        this.problems.push(message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text);
      }
      if (message.method === "Runtime.consoleAPICalled" && message.params.type === "error") {
        this.problems.push(message.params.args.map((a) => a.value ?? a.description).join(" "));
      }
      if (message.method === "Log.entryAdded" && message.params.entry.level === "error") {
        this.problems.push(message.params.entry.text);
      }
      this.replies.get(message.id)?.(message);
    };
    await this.call("Runtime.enable");
    await this.call("Log.enable");
    await this.see("RECEIVE");
    const settings = await this.invoke("get_settings");
    await this.invoke("update_settings", {
      settings: { ...settings, deviceName: this.name, downloadDir: this.downloads, notifications: false },
    });
    await this.evaluate("location.reload()");
    await pause(500);
    await this.see("RECEIVE");
  }

  call(method, params = {}) {
    const id = ++this.sent;
    return new Promise((done, fail) => {
      this.replies.set(id, (m) => (m.error ? fail(new Error(m.error.message)) : done(m.result)));
      this.socket.send(JSON.stringify({ id, method, params }));
    });
  }

  async evaluate(expression) {
    const { result, exceptionDetails } = await this.call("Runtime.evaluate", {
      expression, awaitPromise: true, returnByValue: true,
    });
    if (exceptionDetails) throw new Error(`${this.name}: ${JSON.stringify(exceptionDetails.exception ?? exceptionDetails)}`);
    return result.value;
  }

  invoke(command, args = {}) {
    return this.evaluate(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`);
  }

  async poll(what, probe, limit = 30_000) {
    const end = Date.now() + limit;
    while (Date.now() < end) {
      const value = await probe();
      if (value) return value;
      await pause(100);
    }
    const text = this.socket ? await this.evaluate("document.body?.innerText") : "";
    throw new Error(`${this.name}: no ${what} after ${limit} ms. Screen:\n${text}`);
  }

  see(text, limit) {
    return this.poll(`"${text}"`, () => this.evaluate(`document.body?.innerText.includes(${JSON.stringify(text)})`), limit);
  }

  click(label) {
    const find = `[...document.querySelectorAll("button")].find((b) => b.innerText.trim().startsWith(${JSON.stringify(label)}) && !b.disabled)`;
    return this.poll(`button "${label}"`, () => this.evaluate(`(() => { const b = ${find}; b?.click(); return !!b; })()`));
  }

  async type(selector, text) {
    await this.poll(selector, () => this.evaluate(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); e?.focus(); return !!e; })()`));
    await this.call("Input.insertText", { text });
  }

  drop(paths) {
    return this.invoke("plugin:event|emit", { event: "tauri://drag-drop", payload: { paths, position: { x: 1, y: 1 } } });
  }

  async shot(name) {
    const { data } = await this.call("Page.captureScreenshot");
    fs.writeFileSync(path.join(this.shots, `${name}.png`), Buffer.from(data, "base64"));
  }

  /** Peak memory of the Rust process in MB. */
  peakMemory() {
    const command = `(Get-Process -Id ${this.process.pid}).PeakWorkingSet64`;
    return Math.round(Number(execFileSync("powershell", ["-NoProfile", "-Command", command])) / 2 ** 20);
  }
}
