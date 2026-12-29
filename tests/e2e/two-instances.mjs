// Runs two real copies of ShareFlow on this Windows computer and transfers between them by
// operating their interfaces. Usage: node tests/e2e/two-instances.mjs [app.exe] [folder for screenshots] [size of the large file in MB]
// With 20480 the large transfer is one byte below the limit; that needs 40 GB of free space
// in the folder that TEMP names.
import { createHash, randomFillSync } from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { Instance, pause } from "./instance.mjs";

const exe = path.resolve(process.argv[2] ?? "src-tauri/target/release/shareflow.exe");
const work = fs.mkdtempSync(path.join(os.tmpdir(), "shareflow-e2e-"));
const shots = path.resolve(process.argv[3] ?? path.join(work, "screenshots"));
fs.mkdirSync(shots, { recursive: true });
const LIMIT_MB = 20 * 1024;
const largeMb = Number(process.argv[4] ?? 1024);

function hashes(folder) {
  const list = {};
  for (const entry of fs.readdirSync(folder, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const file = path.join(entry.parentPath, entry.name);
    const hash = createHash("sha256");
    const buffer = Buffer.alloc(8 * 2 ** 20);
    const source = fs.openSync(file, "r");
    for (let read; (read = fs.readSync(source, buffer)) > 0;) hash.update(buffer.subarray(0, read));
    fs.closeSync(source);
    list[path.relative(folder, file)] = hash.digest("hex");
  }
  return list;
}

function equal(actual, expected, what) {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    throw new Error(`${what}: got ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`);
  }
  console.log(`ok  ${what}`);
}

const alice = new Instance({ name: "Alice-PC", port: 9333, exe, work, shots });
const bob = new Instance({ name: "Bob-Laptop", port: 9334, exe, work, shots });

/** Alice offers what she selected, Bob enters the code, and the sender is found by mDNS. */
async function pair() {
  await alice.click("Get share code");
  // The checksum of a large file is computed first.
  const code = await alice.poll("code", async () => (await alice.invoke("get_session"))?.code, 60_000 + largeMb * 50);
  await bob.click("RECEIVE");
  await bob.type("input[inputmode=numeric]", code);
  await bob.click("Connect");
  await alice.see("Bob-Laptop");
}

async function dismiss() {
  await alice.click("Done");
  await bob.click("Done");
  await alice.see("RECEIVE");
  await bob.see("RECEIVE");
}

let failed = false;
try {
  await Promise.all([alice.start(), bob.start()]);
  await pause(1500);
  await alice.shot("1-home");

  const source = path.join(work, "source");
  fs.mkdirSync(path.join(source, "Holiday", "2024", "empty"), { recursive: true });
  const random = (size) => randomFillSync(Buffer.alloc(size));
  fs.writeFileSync(path.join(source, "Holiday", "beach.jpg"), random(3_000_000));
  fs.writeFileSync(path.join(source, "Holiday", "2024", "archive.zip"), random(1_234_567));
  fs.writeFileSync(path.join(source, "Holiday", "2024", "empty.txt"), "");
  fs.writeFileSync(path.join(source, "report.pdf"), random(500_000));

  // Folder, file and text, found through mDNS.
  await alice.click("SEND");
  await pause(500);
  await alice.drop([path.join(source, "Holiday"), path.join(source, "report.pdf")]);
  await alice.see("report.pdf");
  await alice.click("Add text");
  await alice.type("textarea", "Hello <b>Bob</b>");
  await alice.click("Add");
  await alice.shot("2-selection");
  await alice.click("Get share code");
  const code = await alice.poll("code", async () => (await alice.invoke("get_session"))?.code);
  await pause(400);
  await alice.shot("3-code");

  await bob.click("RECEIVE");
  await bob.type("input[inputmode=numeric]", code === "111111" ? "222222" : "111111");
  await bob.click("Connect");
  await bob.see("not correct");
  console.log("ok  wrong code is refused with a clear message");
  await bob.shot("4-wrong-code");
  await bob.evaluate(`document.querySelector("input[inputmode=numeric]").select()`);
  await bob.type("input[inputmode=numeric]", code);
  await bob.click("Connect");
  await alice.see("Bob-Laptop");
  const digits = async (who) => (await who.invoke("get_session")).peer.verification;
  equal(await digits(bob), await digits(alice), "both show the same verification digits");
  await pause(400);
  await alice.shot("5-confirm");
  await alice.click("Send");
  await bob.see("report.pdf");
  await pause(600);
  await bob.shot("6-review");
  await bob.click("Accept");
  await bob.see("Open folder");
  await bob.see("Hello <b>Bob</b>");
  await alice.click("Done");
  await pause(400);
  await bob.shot("7-received");
  equal(hashes(bob.downloads), hashes(source), "folder and file arrived with equal checksums");
  equal(fs.existsSync(path.join(bob.downloads, "Holiday", "2024", "empty")), true, "empty folder was kept");
  await bob.click("Done");
  await bob.see("RECEIVE");

  // One byte below a round size, with real progress.
  const large = path.join(source, "video.mp4");
  const block = random(2 ** 20);
  const file = fs.openSync(large, "w");
  for (let i = 1; i <= largeMb; i++) fs.writeSync(file, block, 0, i === largeMb ? block.length - 1 : block.length);
  fs.closeSync(file);
  await alice.click("SEND");
  await pause(500);
  await alice.drop([large]);
  await alice.see("video.mp4");
  await pair();
  await alice.click("Send");
  const started = Date.now();
  await bob.click("Accept");
  const seen = new Set();
  await bob.poll("end of the large transfer", async () => {
    const session = await bob.invoke("get_session");
    if (session.phase === "transferring") seen.add(session.progress.bytesDone);
    if (seen.size === 4) await bob.shot("8-progress");
    return session.phase === "completed" || session.phase === "failed";
  }, 60_000 + largeMb * 100);
  const seconds = (Date.now() - started) / 1000;
  equal((await bob.invoke("get_session")).phase, "completed", `${largeMb} MB transferred in ${seconds.toFixed(1)} s with ${seen.size} progress values`);
  equal(hashes(bob.downloads)["video.mp4"], hashes(source)["video.mp4"], "large file has an equal checksum");
  console.log(`    peak memory: sender ${alice.peakMemory()} MB, receiver ${bob.peakMemory()} MB`);
  await dismiss();

  // One byte above the limit.
  fs.truncateSync(large, LIMIT_MB * 2 ** 20 + 1);
  await alice.click("SEND");
  await pause(500);
  await alice.drop([large]);
  await alice.see("over the 20 GB limit");
  await pause(300);
  await alice.shot("9-over-limit");
  const refused = await alice.invoke("start_send", { paths: [large], texts: [] }).then(() => "accepted", (e) => String(e));
  equal(refused.includes("transferTooLarge"), true, "a transfer above 20 GB is refused");

  const history = await bob.invoke("list_history");
  equal(history.map((h) => [h.name, h.direction, h.status]), [
    ["video.mp4", "received", "completed"],
    ["Holiday and 2 more", "received", "completed"],
  ], "history lists both transfers");
  await bob.click("History");
  await pause(400);
  await bob.shot("10-history");
} catch (error) {
  failed = true;
  console.error("FAILED", error.message);
} finally {
  for (const instance of [alice, bob]) instance.process?.kill();
  await pause(1500);
  fs.rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
}
console.log(failed ? "end-to-end test failed" : "end-to-end test passed");
process.exit(failed ? 1 : 0);
