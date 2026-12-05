// Real Windows mouse/OLE checks against the actual app and an Explorer folder.
const { app, BrowserWindow, dialog, ipcMain, nativeImage, screen } = require("electron");
const { spawn } = require("node:child_process");
const fs = require("node:fs/promises");
const path = require("node:path");
const assert = require("node:assert/strict");
const { createFixture } = require("./ssh-fixture.cjs");
process.env.JAYXTERM_QA = "1";
process.env.JAYXTERM_NATIVE_DRAG_HELPER = path.resolve(process.argv[2] || ".codex-cache/build/native/jayxterm-drag.exe");
delete process.env.JAYXTERM_LOCAL_DRAG_QA;
require("../src/main.cjs");
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
async function wait(check, message) {
  const until = Date.now() + 15000;
  while (!(await check())) { if (Date.now() > until) throw Error(message); await delay(50); }
}
function command(script, args) {
  return new Promise((resolve, reject) => {
    const child = spawn("powershell.exe", ["-NoProfile", "-NonInteractive", "-File", script, ...args],
      { windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
    let output = "";
    child.stdout.on("data", data => { output += data; }); child.stderr.on("data", data => { output += data; });
    child.on("error", reject); child.on("exit", code => code ? reject(Error(output)) : resolve(output.trim()));
  });
}
async function point(win, selector) {
  const position = await win.webContents.executeJavaScript(`(() => {
    const element = document.querySelector(${JSON.stringify(selector)}); element.scrollIntoView({block:'nearest'});
    const r = element.getBoundingClientRect(); return {x:r.x+r.width/2,y:r.y+r.height/2};
  })()`);
  const bounds = win.getContentBounds();
  return screen.dipToScreenPoint({ x: Math.round(bounds.x + position.x), y: Math.round(bounds.y + position.y) });
}
async function drag(from, to, cancel = false) {
  await command(path.join(__dirname, "windows-drag-mouse.ps1"), ["-FromX", String(from.x), "-FromY", String(from.y),
    "-ToX", String(to.x), "-ToY", String(to.y), ...(cancel ? ["-Cancel"] : [])]);
}
app.whenReady().then(async () => {
  let provider, fixture, root, second;
  const timeout = setTimeout(() => { console.error("Windows drag test timed out"); app.exit(1); }, 120000);
  try {
    const win = BrowserWindow.getAllWindows()[0];
    await win.frontendReady;
    const area = screen.getPrimaryDisplay().workArea;
    win.setBounds({ x: area.x, y: area.y, width: 1000, height: Math.min(850, area.height) });
    win.setAlwaysOnTop(true); win.show(); win.focus();
    root = await fs.mkdtemp(path.resolve(".codex-cache/qa/windows-drag-"));
    const local = path.join(root, "upload.bin"), tree = path.join(root, "upload-tree");
    const bytes = Buffer.from([0, 255, 13, 10, 128, 42]);
    await fs.writeFile(local, bytes); await fs.mkdir(path.join(tree, "empty"), { recursive: true });
    await fs.writeFile(path.join(tree, "中文.bin"), bytes);
    fixture = createFixture();
    fixture.files.set("/home/jay/download.bin", bytes);
    fixture.dirs.add("/home/jay/download-tree"); fixture.dirs.add("/home/jay/download-tree/empty");
    fixture.files.set("/home/jay/download-tree/中文.bin", bytes);
    fixture.listingDelays.set("/home/jay/download-tree", 1500);
    await new Promise(resolve => fixture.server.listen(0, "127.0.0.1", resolve));
    dialog.showMessageBox = async () => ({ response: 1 });
    await win.webContents.executeJavaScript(`(async()=>{
      document.querySelector('#new').click();const f=document.querySelector('#session-form');
      f.elements.name.value='Windows 拖放验收'; f.elements.host.value='127.0.0.1';f.elements.port.value='${fixture.server.address().port}';
      f.elements.username.value='jay';f.elements.password.value='qa-password';document.querySelector('#save-and-connect').click();
    })()`);
    await wait(() => win.webContents.executeJavaScript("document.querySelector('#file-list').textContent.includes('download-tree')"), "SSH files missing");
    provider = new BrowserWindow({ x: area.x + 1020, y: area.y + 40, width: 380, height: 300,
      alwaysOnTop: true, webPreferences: { nodeIntegration: true, contextIsolation: false, backgroundThrottling: false } });
    await provider.loadURL("data:text/html," + encodeURIComponent(`<body style="background:#253448;color:white;padding:25px">
      <p>本地文件拖入测试</p><div id="file" draggable="true" style="padding:20px">upload.bin</div>
      <div id="tree" draggable="true" style="padding:20px">upload-tree</div>
      <script>for(const id of ['file','tree'])document.getElementById(id).ondragstart=e=>{e.preventDefault();require('electron').ipcRenderer.send('qa:local-drag',id)};</script>`));
    ipcMain.on("qa:local-drag", (event, kind) => {
      if (event.sender !== provider.webContents) return;
      event.sender.startDrag({ file: kind === "file" ? local : tree,
        icon: nativeImage.createFromPath(path.resolve("assets/jayxterm.png")).resize({ width: 32, height: 32 }) });
    });
    const destination = await point(win, "#file-list");
    for (const kind of ["file", "tree", "file", "tree"]) {
      provider.show(); provider.focus();
      await drag(await point(provider, "#" + kind), destination);
      await wait(() => fixture.files.has(kind === "file" ? "/home/jay/upload.bin" : "/home/jay/upload-tree/中文.bin"), "Native local upload did not complete");
      assert.deepEqual(fixture.files.get(kind === "file" ? "/home/jay/upload.bin" : "/home/jay/upload-tree/中文.bin"), bytes);
      await wait(() => win.webContents.executeJavaScript("document.querySelector('#transfer-status').textContent.startsWith('完成')"), "Upload stayed locked");
    }
    console.log("PASS: real Windows mouse/OLE local file and directory uploads, including overwrite/retry");
    provider.destroy(); provider = null;
    // The Explorer controller opens only this test folder and closes that window.
    const downloads = path.join(root, "downloads"); await fs.mkdir(downloads);
    const explorerScript = path.join(__dirname, "windows-drag-explorer.ps1");
    const location = JSON.parse(await command(explorerScript, ["-Folder", downloads, "-Action", "open", "-X", String(area.x + 1020), "-Y", String(area.y + 40)]));
    const target = screen.dipToScreenPoint({ x: location.x, y: location.y });
    try {
      for (const name of ["download.bin", "download-tree"]) {
        await win.webContents.executeJavaScript(`document.querySelectorAll('#file-list .file-row').forEach(row=>{if(row.querySelector('.filename').textContent===${JSON.stringify(name)}) row.id='native-download-source';});`);
        win.show(); win.focus();
        await drag(await point(win, "#native-download-source .filename"), target, true);
        await wait(() => win.webContents.executeJavaScript("document.querySelector('#transfer-status').textContent.includes('取消')"), "Cancel did not release native drag");
        await drag(await point(win, "#native-download-source .filename"), target);
        const output = name.endsWith("tree") ? path.join(downloads, name, "中文.bin") : path.join(downloads, name);
        await wait(async () => { try { return (await fs.readFile(output)).equals(bytes); } catch { return false; } }, "Explorer did not receive remote file bytes");
        await wait(() => win.webContents.executeJavaScript("document.querySelector('#transfer-status').textContent === '本地拖放完成'"), "Explorer transfer stayed locked");
        await win.webContents.executeJavaScript("document.querySelector('#native-download-source').removeAttribute('id')");
      }
      assert.ok((await fs.stat(path.join(downloads, "download-tree/empty"))).isDirectory());
      console.log("PASS: real Explorer remote file/directory drop, delayed directory, cancel/retry, empty folder and byte equality");
    } finally { await command(explorerScript, ["-Folder", downloads, "-Action", "close"]); }
    const connectionId = await win.webContents.executeJavaScript("document.querySelector('.tab.active').dataset.connection");
    const authenticated = fixture.authenticated;
    const secondId = await win.webContents.executeJavaScript("api.newWindow()");
    second = BrowserWindow.getAllWindows().find(w => w.webContents.id === secondId);
    await second.frontendReady;
    second.setBounds({ x: area.x + 1020, y: area.y, width: 1000, height: Math.min(850, area.height) });
    second.setAlwaysOnTop(true);
    for (let iteration = 0; iteration < 6; iteration++) {
      const from = iteration % 2 ? second : win, to = iteration % 2 ? win : second;
      await wait(() => from.webContents.executeJavaScript("!document.querySelector('#refresh').disabled"), "Files still loading before tab drag");
      from.show(); from.focus();
      await drag(await point(from, '.tab.active .tab-name'), await point(to, '#welcome:not(.hidden), .terminal-group'));
      await wait(() => to.webContents.executeJavaScript(`Boolean(document.querySelector('.tab[data-connection="${connectionId}"]')) && Boolean(document.querySelector('.terminal-pane.active:not(.moving)'))`), "Native tab drop did not complete");
      await wait(() => from.webContents.executeJavaScript("!document.querySelector('.tab')"), "Source retained moved tab");
    }
    assert.equal(fixture.authenticated, authenticated);
    console.log("PASS: six real mouse cross-window tab drags without reconnecting or leaving frozen source/target panes");
  } catch (error) { console.error(error); process.exitCode = 1; }
  finally {
    clearTimeout(timeout); provider?.destroy(); second?.destroy(); fixture?.close();
    for (const win of BrowserWindow.getAllWindows()) win.destroy();
    // Test files are retained on failure to make reproduction inspectable.
    if (root && !process.exitCode) await fs.rm(root, { recursive: true, force: true });
    app.exit(process.exitCode || 0);
  }
});
