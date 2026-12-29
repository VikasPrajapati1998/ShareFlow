// Opens every screen of two real copies of ShareFlow on this Windows computer, operates the
// controls and saves pictures in the dark and light theme and in the smallest window.
// Usage: node tests/e2e/ui-smoke.mjs [app.exe] [folder for screenshots]
import { randomFillSync } from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { Instance, pause } from "./instance.mjs";

const exe = path.resolve(process.argv[2] ?? "src-tauri/target/release/shareflow.exe");
const work = fs.mkdtempSync(path.join(os.tmpdir(), "shareflow-ui-"));
const shots = path.resolve(process.argv[3] ?? path.join(work, "screenshots"));
fs.mkdirSync(shots, { recursive: true });
const alice = new Instance({ name: "Alice-PC", port: 9333, exe, work, shots });
const bob = new Instance({ name: "Bob-Laptop", port: 9334, exe, work, shots });
let failures = 0;

function check(what, passed, detail = "") {
  console.log(`${passed ? "ok    " : "FAILED"} ${what}${passed ? "" : ` ${detail}`}`);
  if (!passed) failures += 1;
}

/** Pictures of the current screen in each theme and size, with a check for cut-off content. */
async function look(who, name) {
  await pause(350);
  for (const [variant, scheme, size] of [["dark", "dark", null], ["light", "light", null], ["small", "light", [480, 600]]]) {
    await who.call("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: scheme }] });
    if (size) await who.call("Emulation.setDeviceMetricsOverride", { width: size[0], height: size[1], deviceScaleFactor: 1, mobile: false });
    await pause(350);
    const cut = await who.evaluate(`[...document.querySelectorAll("body *")]
      .filter((e) => !e.closest(".sr-only, svg") && e.checkVisibility() && (e.getBoundingClientRect().right > innerWidth + 1 || e.getBoundingClientRect().left < -1))
      .map((e) => e.tagName + ":" + e.innerText?.slice(0, 40)).slice(0, 3)`);
    const unnamed = await who.evaluate(`[...document.querySelectorAll("button, input, select, textarea")]
      .filter((e) => !(e.innerText?.trim() || e.getAttribute("aria-label") || e.getAttribute("aria-labelledby") || e.labels?.length)).length`);
    if (cut.length || unnamed) check(`${name} (${variant}) fits and is labelled`, false, JSON.stringify({ cut, unnamed }));
    await who.shot(`${name}-${variant}`);
  }
  await who.call("Emulation.clearDeviceMetricsOverride");
  await who.call("Emulation.setEmulatedMedia", { features: [] });
  console.log(`seen   ${name}`);
}

/** Sets a labelled field the way a user does. */
const fill = (who, label, value) => who.evaluate(`(() => {
  const e = [...document.querySelectorAll("label")].find((l) => l.innerText.trim().startsWith(${JSON.stringify(label)})).control;
  e.focus();
  const type = e.tagName === "SELECT" ? HTMLSelectElement : HTMLInputElement;
  Object.getOwnPropertyDescriptor(type.prototype, "value").set.call(e, ${JSON.stringify(value)});
  e.dispatchEvent(new Event(e.tagName === "SELECT" ? "change" : "input", { bubbles: true }));
  e.blur();
})()`);

const choose = (who, selector, text) => who.poll(`${selector} "${text}"`, () => who.evaluate(`(() => {
  const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.innerText.trim().startsWith(${JSON.stringify(text)}) || e.getAttribute("aria-label") === ${JSON.stringify(text)}
    || document.getElementById(e.getAttribute("aria-labelledby"))?.innerText.trim() === ${JSON.stringify(text)});
  e?.click();
  return !!e;
})()`));

const inDialog = (who, label) => who.poll(`dialog button "${label}"`, () => who.evaluate(`(() => {
  const b = [...document.querySelectorAll("dialog button")].find((b) => b.innerText.trim().startsWith(${JSON.stringify(label)}));
  b?.click();
  return !!b;
})()`));

const setting = async (who, name) => (await who.invoke("get_settings"))[name];
const phase = (who, wanted, limit) =>
  who.poll(`phase ${wanted}`, async () => (await who.invoke("get_session"))?.phase === wanted, limit);

/** Alice offers `paths`, Bob enters the code. */
async function offer(paths) {
  await alice.click("SEND");
  await pause(400);
  await alice.drop(paths);
  await alice.click("Get share code");
  await phase(alice, "waiting", 60_000);
  const { code } = await alice.invoke("get_session");
  await bob.click("RECEIVE");
  await bob.type("input[inputmode=numeric]", code);
  await bob.click("Connect");
  await phase(alice, "confirming");
}

async function settingsScreen() {
  await alice.click("Settings");
  await alice.see("Maximum transfer size");
  await look(alice, "settings");
  check("the limit is 20 GB from the start", (await setting(alice, "maxTransferMb")) === 20480);
  await fill(alice, "Maximum transfer size", "20481");
  await alice.see("Enter a whole number from 1 to 20480");
  check("a limit above 20 GB is refused", (await setting(alice, "maxTransferMb")) === 20480);
  await fill(alice, "Maximum transfer size", "5000");
  await alice.see("Saved");
  check("a lower limit is saved", (await setting(alice, "maxTransferMb")) === 5000);
  await fill(alice, "Maximum transfer size", "20480");
  await fill(alice, "Device name", "Alice Büro");
  await pause(300);
  check("the device name is saved", (await setting(alice, "deviceName")) === "Alice Büro");
  await fill(alice, "Share codes expire after", "60");
  await pause(300);
  check("the expiry is saved", (await setting(alice, "codeExpirySeconds")) === 60);
  for (const [label, theme] of [["Dark", "dark"], ["Light", "light"], ["System", "system"]]) {
    await choose(alice, "label", label);
    await pause(300);
    check(`theme ${label}`, (await setting(alice, "theme")) === theme);
  }
  for (const [label, name] of [["Automatic discovery", "autoDiscovery"], ["Notifications", "notifications"], ["Save history", "saveHistory"]]) {
    const before = await setting(alice, name);
    await choose(alice, "[role=switch]", label);
    await pause(300);
    const switched = (await setting(alice, name)) === !before;
    await choose(alice, "[role=switch]", label);
    await pause(300);
    check(`switch ${label}`, switched && (await setting(alice, name)) === before);
  }
  await alice.click("Clear history");
  await alice.see("Clear the history?");
  await look(alice, "dialog");
  await inDialog(alice, "Cancel");
  await alice.click("Back");
  await alice.see("Alice Büro is ready");
}

try {
  await Promise.all([alice.start(), bob.start()]);
  await alice.see("is ready");
  await look(alice, "home");
  const main = await alice.evaluate(`[...document.querySelectorAll("main button")].map((b) => b.innerText.split("\\n")[0])`);
  check("the start screen has exactly two main actions", JSON.stringify(main) === '["SEND","RECEIVE"]', JSON.stringify(main));
  await settingsScreen();
  await alice.click("History");
  await pause(300);
  await look(alice, "history-empty");
  await alice.click("Back");

  // Send: text, removing, a missing file, cancelling, a new code after expiry.
  const source = path.join(work, "source");
  fs.mkdirSync(source);
  const long = `${"A very long file name that goes on and on ".repeat(4)}.txt`;
  fs.writeFileSync(path.join(source, long), "long");
  fs.writeFileSync(path.join(source, "photo.png"), randomFillSync(Buffer.alloc(300_000)));
  await alice.click("SEND");
  await pause(300);
  await look(alice, "send-empty");
  await alice.click("Add text");
  await look(alice, "send-text");
  await alice.type("textarea", "A note");
  await alice.evaluate(`document.querySelector("textarea").form.requestSubmit()`);
  await alice.drop([path.join(source, long), path.join(source, "photo.png"), path.join(source, "missing.txt")]);
  await alice.see("left out");
  await look(alice, "send-selection");
  await alice.click("Dismiss");
  await choose(alice, "button", "Remove photo.png");
  await alice.see("2 items to send");
  check("an item can be removed", true);
  await alice.click("Get share code");
  await alice.see("Waiting for receiver");
  await look(alice, "send-code");
  await alice.see("The code has expired", 75_000);
  await look(alice, "send-expired");
  await alice.click("New code");
  await alice.see("Waiting for receiver");
  check("an expired code can be renewed", true);
  await alice.click("Cancel");
  await alice.see("Try again");
  await look(alice, "send-cancelled");
  await alice.click("Done");
  await alice.see("RECEIVE");

  // Receive: nobody there, a wrong address, an address outside the local network.
  await bob.click("RECEIVE");
  await look(bob, "receive-code");
  await bob.type("input[inputmode=numeric]", "12ab34567");
  const typed = await bob.evaluate(`document.querySelector("input[inputmode=numeric]").value`);
  check("the code field keeps six digits only", typed === "123456", typed);
  await bob.click("Connect");
  await bob.see("No sender was found");
  await look(bob, "receive-nobody");
  await bob.click("Enter a code again");
  await bob.see("Sender’s address");
  await bob.type("input[inputmode=numeric]", "123456");
  await fill(bob, "Sender", "8.8.8.8:80");
  await bob.click("Connect");
  await bob.poll("a refusal", () => bob.evaluate(`!!document.querySelector("[role=alert]")`));
  await look(bob, "receive-bad-address");
  check("an internet address is refused", !(await bob.invoke("get_session")));
  await bob.click("Cancel");
  await bob.see("SEND");

  // Sender declines, then receiver declines.
  const photo = path.join(source, "photo.png");
  await offer([photo]);
  await look(alice, "confirm");
  await look(bob, "receive-waiting");
  await alice.click("Decline");
  await bob.see("declined");
  await look(bob, "receive-declined");
  await bob.click("Done");
  await alice.click("Cancel");
  await alice.click("Done");
  await offer([photo]);
  await alice.click("Send");
  await bob.see("Accept this transfer?");
  await look(alice, "send-awaiting-approval");
  await bob.click("Decline");
  await alice.see("declined");
  await alice.click("Done");
  await bob.click("Done");

  // An existing file: replaced only after asking.
  fs.writeFileSync(path.join(bob.downloads, "photo.png"), "mine");
  await offer([photo, path.join(source, long)]);
  await alice.click("Send");
  await bob.see("already in this folder");
  await look(bob, "review-conflict");
  await bob.click("Replace all");
  await bob.click("Accept");
  await bob.see("Replace 1 file?");
  await look(bob, "replace-dialog");
  check("nothing is replaced before the answer", fs.readFileSync(path.join(bob.downloads, "photo.png"), "utf8") === "mine");
  await inDialog(bob, "Cancel");
  await bob.click("Rename all");
  await bob.click("Accept");
  await bob.see("Open folder");
  check("rename keeps both files", fs.readdirSync(bob.downloads).length === 3 && fs.readFileSync(path.join(bob.downloads, "photo.png"), "utf8") === "mine");
  await look(alice, "sent");
  await look(bob, "received");
  await alice.click("Done");
  await bob.click("Done");
  await bob.click("History");
  await look(bob, "history");
  await bob.click("Back");

  // The receiver's app is closed in the middle of a large transfer.
  const large = path.join(source, "large.bin");
  const block = randomFillSync(Buffer.alloc(2 ** 20));
  const file = fs.openSync(large, "w");
  for (let i = 0; i < 6 * 1024; i++) fs.writeSync(file, block);
  fs.closeSync(file);
  const before = fs.readdirSync(bob.downloads).length;
  await offer([large]);
  await alice.click("Send");
  await bob.click("Accept");
  await alice.poll("some progress", async () => (await alice.invoke("get_session")).progress?.bytesDone > 200 * 2 ** 20);
  await look(alice, "sending");
  bob.process.kill();
  await phase(alice, "reconnecting");
  await look(alice, "reconnecting");
  await pause(1500);
  await bob.start();
  check("a closed receiver does not continue, and its partial data is removed",
    fs.readdirSync(bob.downloads).length === before && !(await bob.invoke("get_session")));
  await alice.click("Cancel");
  await alice.click("Done");
  await alice.see("RECEIVE");

  for (const who of [alice, bob]) check(`no script errors in ${who.name}`, who.problems.length === 0, who.problems.join(" | "));
} catch (error) {
  failures += 1;
  console.error("FAILED", error.message);
  for (const who of [alice, bob]) await who.shot(`failure-${who.name}`).catch(() => {});
} finally {
  for (const who of [alice, bob]) who.process?.kill();
  await pause(1500);
  fs.rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
}
console.log(failures ? `UI smoke test: ${failures} failed` : "UI smoke test passed");
process.exit(failures ? 1 : 0);
