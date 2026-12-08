const assert = require("node:assert/strict");
const { dialog } = require("electron");
const fs = require("node:fs/promises");
const path = require("node:path");
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));

async function check(win, fixture) {
  const id = await win.webContents.executeJavaScript("document.querySelector('.tab.active').dataset.connection");
  const remote = "/home/jay/stalled-download.bin";
  const bytes = Buffer.alloc(128 * 1024, 0x5a);
  const folder = await fs.mkdtemp(path.resolve(".codex-cache/qa/sftp-timeout-"));
  const local = path.join(folder, "download.bin");
  const saveDialog = dialog.showSaveDialog;
  const authenticated = fixture.authenticated;
  fixture.files.set(remote, bytes); fixture.stalledReads.add(remote);
  dialog.showSaveDialog = async () => ({ canceled: false, filePath: local });
  const transfer = `api.transfer(${JSON.stringify({ id, action: "download", path: remote })})`;
  try {
    const started = Date.now();
    const pending = win.webContents.executeJavaScript(`${transfer}.then(() => '', error => error.message)`);
    await delay(400);
    const busy = await win.webContents.executeJavaScript(`${transfer}.then(() => '', error => error.message)`);
    assert.match(busy, /当前传输/);
    const listing = await win.webContents.executeJavaScript(`api.list(${JSON.stringify({ id, path: "/home/jay" })})`);
    assert.ok(listing.files.some(entry => entry.name === "stalled-download.bin"));
    await win.webContents.executeJavaScript(`new Promise((resolve, reject) => {
      const timer = setTimeout(() => { off(); reject(Error('Shell blocked during transfer')); }, 3000);
      const off = api.onEvent(message => {
        if (message.id === ${JSON.stringify(id)} && message.type === 'data' && atob(message.data).includes('responsive-during-transfer')) {
          clearTimeout(timer); off(); resolve();
        }
      });
      api.send({type:'input',id:${JSON.stringify(id)},data:${JSON.stringify("responsive-during-transfer\r")}});
    })`);
    assert.match(await pending, /30 秒无响应/);
    assert.ok(Date.now() - started >= 29000, "Production inactivity deadline must be exercised");
    fixture.stalledReads.delete(remote);
    const result = await win.webContents.executeJavaScript(transfer);
    assert.equal(result.bytes, bytes.length);
    assert.deepEqual(await fs.readFile(local), bytes);
    assert.equal(fixture.authenticated, authenticated);
    console.log("PASS: production 30-second inactivity timeout, busy-lock release, shell/list responsiveness and retry without SSH reconnect");
  } finally {
    dialog.showSaveDialog = saveDialog;
    fixture.stalledReads.delete(remote); fixture.files.delete(remote);
    await fs.rm(folder, { recursive: true, force: true });
  }
}
module.exports = { check };
