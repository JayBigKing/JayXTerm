const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const path = require("node:path");
const { fork } = require("node:child_process");
const { createFixture } = require("../scripts/ssh-fixture.cjs");

test("cancel stalled uploads/downloads/manifests and retry without losing SSH shell or file browsing", { timeout: 15000 }, async t => {
  const fixture = createFixture();
  await new Promise(resolve => fixture.server.listen(0, "127.0.0.1", resolve));
  const dir = await fs.mkdtemp(path.resolve(".codex-cache/tmp/sftp-cancel-"));
  const local = path.join(dir, "source.bin");
  const bytes = Buffer.alloc(128 * 1024, 0x5a);
  await fs.writeFile(local, bytes);
  const worker = fork(path.join(__dirname, "ssh-worker.cjs"), [], {
    stdio: ["ignore", "ignore", "inherit", "ipc"], env: { ...process.env, ELECTRON_RUN_AS_NODE: "1" },
  });
  t.after(async () => { worker.kill(); fixture.close(); await fs.rm(dir, { recursive: true, force: true }); });
  const inbox = [], waiting = new Set();
  worker.on("message", message => {
    if (message.type === "hostkey") worker.send({ type: "verify", id: message.id, accept: true });
    if (message.type === "data") worker.send({ type: "ack", id: message.id, bytes: message.bytes });
    const waiter = [...waiting].find(w => w.predicate(message));
    if (waiter) { waiting.delete(waiter); clearTimeout(waiter.timer); waiter.resolve(message); }
    else inbox.push(message);
  });
  const wait = predicate => {
    const index = inbox.findIndex(predicate);
    if (index >= 0) return Promise.resolve(inbox.splice(index, 1)[0]);
    return new Promise((resolve, reject) => {
      const entry = { predicate, resolve, timer: setTimeout(() => { waiting.delete(entry); reject(Error("Worker response timed out")); }, 4000) };
      waiting.add(entry);
    });
  };
  worker.send({ type: "connect", id: "one", config: { host: "127.0.0.1", port: fixture.server.address().port, username: "jay" }, password: "qa-password" });
  await wait(m => m.type === "ready");
  const rpc = async (rid, action, remote, file) => {
    worker.send({ type: "sftp", id: "one", rid, action, path: remote, local: file });
    return wait(m => m.type === "result" && m.rid === rid);
  };
  for (const action of ["upload", "download", "drag-manifest"]) {
    const remote = "/home/jay/" + action + ".bin";
    const manifest = action === "drag-manifest";
    const stalled = manifest ? fixture.stalledListings : action === "upload" ? fixture.stalledWrites : fixture.stalledReads;
    if (manifest) fixture.dirs.add(remote);
    else fixture.files.set(remote, bytes);
    stalled.add(remote);
    const output = action === "upload" ? local : path.join(dir, "download.bin");
    const result = rpc("stalled-" + action, action, remote, output);
    await wait(m => m.type === "transfer-activity" && m.rid === "stalled-" + action);
    await new Promise(resolve => setTimeout(resolve, 100));
    worker.send({ type: "input", id: "one", data: "still-responsive-" + action + "\r" });
    await wait(m => m.type === "data" && Buffer.from(m.data, "base64").toString().includes("still-responsive-" + action));
    const listing = await rpc("list-" + action, "list", "/home/jay");
    assert.equal(listing.error, undefined, "Listing remains usable during a stalled transfer");
    worker.send({ type: "cancel-request", rid: "stalled-" + action });
    assert.match((await result).error, /取消/);
    stalled.delete(remote);
    const retry = await rpc("retry-" + action, action, remote, output);
    assert.equal(retry.error, undefined);
    if (manifest) assert.equal(retry.result[0].remote, remote);
    else {
      assert.equal(retry.result.bytes, bytes.length);
      assert.deepEqual(action === "upload" ? fixture.files.get(remote) : await fs.readFile(output), bytes);
    }
  }
  assert.equal(fixture.authenticated, 1, "Cancellation must not reconnect SSH");
});
