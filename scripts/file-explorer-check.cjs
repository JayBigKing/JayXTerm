const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { BrowserWindow } = require("electron");

const run = (win, source) => win.webContents.executeJavaScript(`(async () => {
  const $ = selector => document.querySelector(selector);
  const openQuickAccess = panel => {
    const list = panel.querySelector('.file-list');
    const toolbar = panel.querySelector('.explorer-toolbar').getBoundingClientRect();
    const star = panel.querySelector('.explorer-address [data-action="quick"]');
    const menu = panel.querySelector('.explorer-quick');
    const before = list.getBoundingClientRect();
    if (menu.matches(':popover-open') || Math.abs(toolbar.bottom - before.top) > 1)
      throw new Error('Expected closed quick access and navigation directly above the file list');
    star.click();
    const bounds = menu.getBoundingClientRect();
    if (!menu.matches(':popover-open') || bounds.width < 150 || bounds.left < 0 ||
        bounds.bottom > innerHeight + 1 || Math.abs(bounds.right - star.getBoundingClientRect().right) > 1)
      throw new Error('Quick access is misplaced: ' + JSON.stringify(bounds));
    if (list.getBoundingClientRect().top !== before.top)
      throw new Error('Quick access displaced the file list');
    return menu;
  };
  const wait = async check => {
    for (let i = 0; i < 120; i++) {
      if (check()) return;
      await new Promise(resolve => setTimeout(resolve, 30));
    }
    throw new Error('Explorer UI timed out: ' + $('#remote-path')?.value + ' / ' + $('.explorer-notice')?.textContent);
  };
  ${source}
})()`);
const navigate = (win, directory) => run(win, `
  $('#remote-path').value = ${JSON.stringify(directory)};
  $('#path-form').requestSubmit();
  await wait(() => $('#remote-path').value === ${JSON.stringify(directory)} && !$('#refresh').disabled);
`);

async function check(win, fixture) {
  for (const directory of ["/", "/home", "/var", "/var/log", "/slow", "/home/jay/projects/测试 100%"])
    fixture.dirs.add(directory);
  let other;
  try {
    await run(win, `$('#mode-files').click(); await wait(() => !$('#refresh').disabled);`);
    await navigate(win, "/home/jay/projects");
    await run(win, `
      $('#file-back').focus();
      $('#file-back').click();
      await wait(() => $('#remote-path').value === '/home/jay' && !$('#refresh').disabled);
      if (!$('#files-panel').contains(document.activeElement)) throw new Error('Navigation lost keyboard focus');
      $('#refresh').click();
      await wait(() => !$('#refresh').disabled);
      if ($('#file-forward').disabled) throw new Error('Refreshing destroyed the forward branch');
      $('#file-forward').click();
      await wait(() => $('#remote-path').value === '/home/jay/projects' && !$('#refresh').disabled);
      $('#up').click();
      await wait(() => $('#remote-path').value === '/home/jay' && !$('#refresh').disabled);
    `);
    await navigate(win, "/var/log");
    await run(win, `
      $('#file-back').click();
      await wait(() => $('#remote-path').value === '/home/jay' && !$('#refresh').disabled);
    `);
    await navigate(win, "/home/jay/projects/测试 100%");
    await run(win, `
      if (!$('#file-forward').disabled) throw new Error('A new visit retained the abandoned forward branch');
      $('#file-explorer-tools .breadcrumb[data-path="/home/jay"]').click();
      await wait(() => $('#remote-path').value === '/home/jay' && !$('#refresh').disabled);
    `);
    fixture.deniedReads.add("/blocked");
    await run(win, `
      const before = $('#file-list').textContent;
      const backDisabled = $('#file-back').disabled;
      $('#remote-path').value = '/blocked'; $('#path-form').requestSubmit();
      await wait(() => !$('#refresh').disabled && $('#file-explorer-tools .explorer-notice.error'));
      if ($('#remote-path').value !== '/home/jay' || $('#file-list').textContent !== before || $('#file-back').disabled !== backDisabled)
        throw new Error('Failed navigation discarded the current directory or changed history');
    `);
    // A late SFTP result must not overwrite an explicit Shell-directory sync.
    fixture.listingDelays.set("/slow", 300);
    [...fixture.streams][0].write("\x1b]7;file://fixture/home/jay\x07");
    await new Promise(resolve => setTimeout(resolve, 100));
    await run(win, `
      $('#remote-path').value = '/slow'; $('#path-form').requestSubmit();
      if (!$('#file-back').disabled) throw new Error('Navigation remained enabled during a pending request');
      $('#sync-cwd').click();
      await wait(() => !$('#refresh').disabled);
      await new Promise(resolve => setTimeout(resolve, 450));
      if ($('#remote-path').value !== '/home/jay') throw new Error('A stale listing overwrote the current directory');
    `);
    await navigate(win, "/");
    await run(win, `
      if (!$('#up').disabled) throw new Error('Root directory still has an enabled parent button');
      const menu = openQuickAccess($('#files-panel'));
      menu.querySelector('.shortcut-open[data-path="."]').click();
      if (menu.matches(':popover-open')) throw new Error('Shortcut did not dismiss quick access');
      await wait(() => $('#remote-path').value === '/home/jay' && !$('#refresh').disabled);
      const crumbs = $('#file-explorer-tools .explorer-breadcrumbs');
      crumbs.focus();
      crumbs.dispatchEvent(new KeyboardEvent('keydown', {key:'l', code:'KeyL', ctrlKey:true, bubbles:true, cancelable:true}));
      if ($('#remote-path').hidden || document.activeElement !== $('#remote-path')) throw new Error('Ctrl+L did not edit the address');
      $('#remote-path').dispatchEvent(new KeyboardEvent('keydown', {key:'Escape', bubbles:true, cancelable:true}));
      if (!$('#remote-path').hidden) throw new Error('Escape did not restore breadcrumbs');
      const width = $('.sidebar').getBoundingClientRect().width;
      $('#sidebar-resize').dispatchEvent(new KeyboardEvent('keydown', {key:'ArrowRight', bubbles:true, cancelable:true}));
      if ($('.sidebar').getBoundingClientRect().width <= width) throw new Error('Sidebar cannot resize');
      const expanded = $('.sidebar').offsetWidth;
      $('#sidebar-fold').click();
      window.dispatchEvent(new Event('resize'));
      if ($('.sidebar').offsetWidth !== 36 || $('#sidebar-resize').checkVisibility())
        throw new Error('Folded sidebar should only show the rail');
      $('#mode-files').click();
      if ($('.sidebar').offsetWidth !== expanded || !$('#files-panel').checkVisibility())
        throw new Error('Unfolding lost the expanded width or file view');
      $('#sidebar-resize').dispatchEvent(new MouseEvent('dblclick', {bubbles:true}));
      if ($('.sidebar').offsetWidth !== 224) throw new Error('Sidebar did not reset to 224px');
    `);
    await navigate(win, "/home/jay/projects");
    await run(win, `
      await wait(() => !$('#file-pin').disabled); $('#file-pin').click();
      await wait(() => $('#file-explorer-tools [data-bookmark-path="/home/jay/projects"]') && !$('#file-pin').disabled);
      const menu = openQuickAccess($('#files-panel'));
      const row = menu.querySelector('[data-bookmark-path="/home/jay/projects"]');
      row.querySelector('[data-action="edit"]').click();
      row.querySelector('input').value = '项目代码 <开发>';
      row.querySelector('form').requestSubmit();
      await wait(() => $('#file-explorer-tools .shortcut-open[title="/home/jay/projects"]')?.textContent.includes('项目代码 <开发>'));
      menu.hidePopover();
    `);
    const id = await run(win, `return window.api.newWindow();`);
    other = BrowserWindow.getAllWindows().find(window => window.webContents.id === id);
    await other.frontendReady;
    fixture.files.set("/home/jay/projects/同名.txt", Buffer.from("nested"));
    fixture.files.set("/home/jay/同名.txt", Buffer.from("home"));
    await run(other, `
      const local = () => [...document.querySelectorAll('.session')].find(row => row.textContent.includes('本地验收服务器'));
      await wait(local);
      if ($('.side-modes').checkVisibility() || local().offsetHeight !== 29)
        throw new Error('Expected a compact connection tree before SSH connects');
      const group = () => $('.group-heading[title="本地"]');
      group().click();
      if (local().checkVisibility()) throw new Error('Nested group did not collapse');
      const search = query => {
        $('#search').value = query;
        $('#search').dispatchEvent(new Event('input'));
      };
      search('开发环境/本地');
      if (!local().checkVisibility()) throw new Error('Search did not reveal the nested session');
      search('');
      if (local().checkVisibility()) throw new Error('Search discarded the previous group state');
      group().click();
      local().querySelector('button').click();
      await wait(() => $('#remote-path').value === '/home/jay' && !$('#refresh').disabled);
      await wait(() => $('#file-explorer-tools .shortcut-open[title="/home/jay/projects"]')?.textContent.includes('项目代码 <开发>'));
      if (!$('#file-back').disabled) throw new Error('Independent connection inherited another tab history');
      if (!$('#files-panel').checkVisibility() || !local().classList.contains('connected'))
        throw new Error('First connection did not open the file tree');
      const project = () => $('#file-list [data-directory$="/projects"]');
      const nested = () => $('#file-list [data-path$="/projects/drop.txt"]');
      const home = $('#remote-path').value;
      project().querySelector('.tree-toggle').click();
      await wait(nested);
      if ($('#remote-path').value !== home || !$('#file-back').disabled)
        throw new Error('Expanding a folder navigated the active session');
      project().querySelector('.tree-toggle').click();
      if (nested()) throw new Error('Folded folder still shows its children');
      project().querySelector('.filename').click();
      await wait(() => $('#remote-path').value === home + '/projects' && nested());
      if (project().querySelector('.delete-one')) throw new Error('Current directory must not be deletable');
      $('#mode-sessions').click();
      local().querySelector('button').click();
      await wait(() => document.querySelectorAll('.tab').length === 2 && $('#remote-path').value === home && !$('#refresh').disabled);
      if (!$('#session-panel').checkVisibility()) throw new Error('Second connection changed the manual sidebar choice');
      $('#mode-files').click();
      if (nested()) throw new Error('New tab inherited the first tree');
      $('.tab.active .close').click();
      if ($('#remote-path').value !== home + '/projects' || !nested())
        throw new Error('Switching tabs lost the first directory or expanded branch');
      $('#file-back').click();
      await wait(() => $('#remote-path').value === home && !$('#refresh').disabled);
      const child = $('#file-list [data-path$="/projects/同名.txt"]');
      child.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
      [...document.querySelectorAll('#sidebar-menu button')].find(button => button.textContent.includes('重命名')).click();
      $('#file-name').value = '重命名.txt';
      $('#file-name-form').requestSubmit();
      await wait(() => $('#file-list [data-path$="/projects/重命名.txt"]'));
      if ($('#remote-path').value !== home || $('#file-list [data-path$="/projects/同名.txt"]'))
        throw new Error('Rename navigated away from home or left a stale branch');
      $('#upload').click();
      $('#new-directory').click();
      $('#file-name').value = '新建目录';
      $('#file-name-form').requestSubmit();
      await wait(() => $('#file-list [data-directory$="/新建目录"]') && !$('#refresh').disabled);
      openQuickAccess($('#files-panel')).querySelector('[data-bookmark-path="/home/jay/projects"] [data-action="remove"]').click();
      await wait(() => !$('#file-explorer-tools [data-bookmark-path="/home/jay/projects"]'));
    `);
    assert.equal(fixture.files.get("/home/jay/同名.txt").toString(), "home");
    assert.equal(fixture.files.get("/home/jay/projects/重命名.txt").toString(), "nested");
    assert.ok(fixture.dirs.has("/home/jay/新建目录"));
    console.log("PASS: compact sidebar, group search, fold and restore, per-tab trees and nested SFTP actions");
    await run(win, `
      await wait(() => !$('#file-explorer-tools [data-bookmark-path="/home/jay/projects"]') && !$('#file-pin').disabled);
      $('#file-pin').click();
      await wait(() => $('#file-pin').getAttribute('aria-pressed') === 'true');
    `);
    const saved = JSON.parse(fs.readFileSync(path.resolve(".codex-cache/qa/profile/file-bookmarks.json"), "utf8"));
    assert.equal(saved.bookmarks.length, 1);
    assert.equal(saved.bookmarks[0].path, "/home/jay/projects");
    await run(win, `
      const sessions = await window.api.sessions();
      const otherSession = sessions.find(session => session.name !== '本地验收服务器');
      if ((await window.api.fileBookmarks.list({sessionId:otherSession.id})).length) throw new Error('Bookmarks leaked across saved sessions');
      $('#file-workspace-toggle').click();
      await wait(() => document.querySelector('.workspace-files') && !document.querySelector('.workspace-files [data-action="refresh"]').disabled);
    `);
    // Entering file space synchronizes to the Shell directory, using the same history.
    await run(win, `
      const workspace = $('.workspace-files');
      await wait(() => workspace.querySelector('input').value === '/home/jay');
      // Transfer icons need a visible baseline below the arrow, unlike search navigation.
      for (const selector of ['#upload', '#file-list .download-one', '.workspace-files .download-one']) {
        const path = $(selector).querySelector('svg path');
        const hasBaseline = path && [16, 17, 18].some(y =>
          [5, 10, 15].every(x => path.isPointInStroke(new DOMPoint(x, y))));
        if (!hasBaseline || !path.checkVisibility()) throw new Error('Missing transfer icon baseline: ' + selector);
      }
      openQuickAccess(workspace).hidePopover();
      workspace.querySelector('[data-action="back"]').click();
      await wait(() => workspace.querySelector('input').value === '/home/jay/projects' && !workspace.querySelector('[data-action="refresh"]').disabled);
      if ($('#remote-path').value !== '/home/jay/projects') throw new Error('Sidebar and file space diverged');
      $('#file-workspace-toggle').click();
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    `);
    fs.writeFileSync(path.resolve(".codex-cache/qa/file-explorer.png"), (await win.webContents.capturePage()).toPNG());
    const originalSize = win.getSize();
    const originalZoom = win.webContents.getZoomFactor();
    try {
      for (const zoom of [1, 1.25, 1.5]) {
        win.setSize(1000, 700);
        win.webContents.setZoomFactor(zoom);
        await new Promise(resolve => setTimeout(resolve, 120));
        await run(win, `
          $('#sidebar-resize').dispatchEvent(new KeyboardEvent('keydown', {key:'Home', bubbles:true}));
          const menu = openQuickAccess($('#files-panel'));
          const panel = $('#files-panel').getBoundingClientRect();
          for (const selector of ['.explorer-toolbar', '.explorer-address', '.explorer-shortcuts']) {
            const element = $('#file-explorer-tools').querySelector(selector);
            const rect = element.getBoundingClientRect();
            if (rect.right > panel.right + 1 || element.scrollWidth > element.clientWidth + 1) throw new Error('Narrow explorer overflow: ' + selector);
          }
          if ($('#file-list').getBoundingClientRect().height < 80) throw new Error('Quick access hid the file list');
          menu.hidePopover();
        `);
      }
      fs.writeFileSync(path.resolve(".codex-cache/qa/file-explorer-150.png"), (await win.webContents.capturePage()).toPNG());
    } finally {
      win.webContents.setZoomFactor(originalZoom);
      win.setSize(...originalSize);
      await run(win, `$('#sidebar-resize').dispatchEvent(new MouseEvent('dblclick', {bubbles:true}));`);
    }
    await navigate(win, "/home/jay");
    console.log("PASS: explorer history, refresh, breadcrumbs, failure recovery, stale listings, quick access persistence/isolation/sync, keyboard navigation and shared file space");
  } finally {
    fixture.files.delete("/home/jay/同名.txt");
    fixture.files.delete("/home/jay/projects/同名.txt");
    fixture.files.delete("/home/jay/projects/重命名.txt");
    fixture.dirs.delete("/home/jay/新建目录");
    fixture.deniedReads.clear();
    fixture.listingDelays.clear();
    other?.destroy();
  }
}
module.exports = { check };
