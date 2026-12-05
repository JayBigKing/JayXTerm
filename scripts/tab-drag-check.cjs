const assert = require("node:assert/strict");
const { BrowserWindow } = require("electron");
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
async function wait(check) {
  for (let i = 0; i < 200; i++) { if (await check()) return; await delay(25); }
  throw Error("Cross-window tab drag timed out");
}
async function check(source, fixture) {
  const id = await source.webContents.executeJavaScript("document.querySelector('.tab.active').dataset.connection");
  const selector = `.tab[data-connection="${id}"]`;
  const auth = fixture.authenticated;
  const wid = await source.webContents.executeJavaScript("api.newWindow()");
  const target = BrowserWindow.getAllWindows().find(win => win.webContents.id === wid);
  await target.frontendReady;
  try {
    assert.equal(source.webContents.getBackgroundThrottling(), false);
    for (let index = 0; index < 8; index++) {
      const from = index % 2 ? target : source, to = index % 2 ? source : target;
      await wait(() => from.webContents.executeJavaScript(`!document.querySelector('#refresh').disabled`));
      const data = await from.webContents.executeJavaScript(`(() => {
        const data = new DataTransfer();
        document.querySelector(${JSON.stringify(selector)}).dispatchEvent(new DragEvent('dragstart', { bubbles: true, cancelable: true, dataTransfer: data }));
        return Object.fromEntries([...data.types].map(type => [type, data.getData(type)]));
      })()`);
      assert.ok(data["application/x-jayxterm-window-tab"]);
      if (index === 0) from.minimize();
      await to.webContents.executeJavaScript(`(() => {
        const data = new DataTransfer();
        for (const [type, value] of Object.entries(${JSON.stringify(data)})) data.setData(type, value);
        const group = document.querySelector('#welcome:not(.hidden)') || [...document.querySelectorAll('.terminal-group')].at(-1);
        group.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: data }));
      })()`);
      await wait(() => to.webContents.executeJavaScript(`Boolean(document.querySelector(${JSON.stringify(selector)})) && Boolean(document.querySelector('.terminal-pane.active:not(.moving)'))`));
      await wait(async () => !(await from.webContents.executeJavaScript(`Boolean(document.querySelector(${JSON.stringify(selector)}))`)));
      if (index === 0) from.restore();
      assert.equal(await to.webContents.executeJavaScript(`document.querySelector(${JSON.stringify(selector)}).closest('.terminal-group') === [...document.querySelectorAll('.terminal-group')].at(-1)`), true);
      const rejected = await to.webContents.executeJavaScript(`api.dropTab(${JSON.stringify(data["application/x-jayxterm-window-tab"])}).then(() => '', e => e.message)`);
      assert.match(rejected, /失效/);
      if (index === 0) await to.webContents.executeJavaScript("document.querySelector('#split-add').click()");
    }
    // The move commits before the destination's automatic directory refresh.
    // Leave the shared smoke workspace ready for the next navigation check.
    await wait(() => source.webContents.executeJavaScript("!document.querySelector('#refresh').disabled"));
    assert.equal(fixture.authenticated, auth);
    console.log("PASS: eight cross-window tab drops, target split selection, minimized source, one-use tokens and no SSH reconnect");
  } finally { target.allowClose = true; target.close(); source.restore(); }
}
module.exports = { check };
