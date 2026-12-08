export function installSessionKeys({ api, changed }) {
  const $ = selector => document.querySelector(selector);
  const editor = $("#editor"), form = $("#session-form");
  const generator = $("#key-generator"), generationForm = $("#key-generator-form");
  let version = 0, generating = false;
  function mode() {
    const key = form.elements.authType.value === "key";
    for (const [selector, enabled] of [["#session-key-fields", key], ["#session-password-fields", !key]]) {
      const panel = $(selector);
      panel.hidden = !enabled;
      for (const control of panel.querySelectorAll("input, button")) control.disabled = !enabled;
    }
    $("#copy-public-key").disabled = !key || !form.elements.privateKeyPath.value;
  }
  function selected(key, passphrase = "") {
    version++;
    changed();
    form.elements.privateKeyPath.value = key.path;
    form.elements.passphrase.value = passphrase;
    form.elements.passphrase.placeholder = key.encrypted ? "输入私钥保护口令" : "此私钥未加密，无需口令";
    form.elements.rememberPassphrase.checked = false;
    $("#form-error").textContent = "";
    $("#session-key-status").textContent = key.encrypted ? "已选择加密私钥。复制公钥或连接时需要保护口令。" : "已选择私钥。请先将公钥添加到服务器。";
    $("#session-key-status").className = "";
    mode();
  }
  form.elements.authType.onchange = () => {
    version++;
    changed();
    $("#form-error").textContent = $("#test-status").textContent = "";
    mode();
  };
  $("#choose-private-key").onclick = async () => {
    const current = version;
    try {
      const key = await api.sshKeys.choose();
      if (key && version === current && editor.open) selected(key);
    } catch (error) { if (version === current) $("#form-error").textContent = error.message; }
  };
  $("#copy-public-key").onclick = async () => {
    const current = version;
    try {
      const result = await api.sshKeys.copyPublic(Object.fromEntries(new FormData(form)));
      if (version !== current || !editor.open) return;
      $("#session-key-status").textContent = "公钥已复制，可粘贴到平台。指纹：" + result.fingerprint;
      $("#session-key-status").className = "success";
      $("#form-error").textContent = "";
    } catch (error) { if (version === current) $("#form-error").textContent = error.message; }
  };
  $("#generate-private-key").onclick = () => {
    generationForm.reset();
    $("#key-generator-status").textContent = "";
    generator.showModal();
  };
  $("#key-generator-cancel").onclick = () => generator.close();
  generator.addEventListener("cancel", event => { if (generating) event.preventDefault(); });
  generator.addEventListener("close", () => generationForm.reset());
  generationForm.onsubmit = async event => {
    event.preventDefault();
    if (generating) return;
    const options = Object.fromEntries(new FormData(generationForm));
    const status = $("#key-generator-status");
    if (options.passphrase !== options.confirmation) {
      status.textContent = "两次输入的保护口令不一致";
      status.className = "error";
      return;
    }
    const current = version;
    generating = true;
    for (const control of generationForm.elements) control.disabled = true;
    status.className = "";
    status.textContent = "请选择保存位置，正在生成密钥…";
    try {
      const key = await api.sshKeys.generate(options);
      if (!key) { status.textContent = "已取消保存，可重新选择位置。"; return; }
      if (version === current && editor.open) selected(key, options.passphrase);
      generator.close();
    } catch (error) { status.textContent = error.message; status.className = "error"; }
    finally {
      generating = false;
      for (const control of generationForm.elements) control.disabled = false;
    }
  };
  editor.addEventListener("close", () => {
    version++;
    form.elements.passphrase.value = "";
    generationForm.reset();
  });
  return {
    reset(session) {
      version++;
      form.elements.authType.value = session.authType || "password";
      form.elements.privateKeyPath.value = session.privateKeyPath || "";
      form.elements.passphrase.value = "";
      form.elements.passphrase.placeholder = session.hasPassphrase ? "已保存 · 留空保留保护口令" : "私钥未加密时留空";
      form.elements.rememberPassphrase.checked = Boolean(session.hasPassphrase);
      $("#session-key-status").textContent = "";
      mode();
    },
  };
}
