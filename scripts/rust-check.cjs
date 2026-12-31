const { createFixture } = require('./ssh-fixture.cjs');
const { spawn, spawnSync } = require('node:child_process');
const path = require('node:path');
const fs = require('node:fs');
async function main() {
  const binary = process.platform === 'win32' ? 'jayxterm-native.exe' : 'jayxterm-native';
  const executable = process.argv[2] || path.join('.codex-cache', 'rust-target', 'debug', binary);
  const root = path.resolve('.codex-cache/native-qa', String(Date.now()));
  fs.mkdirSync(root, { recursive: true });
  const keys = spawnSync(path.resolve(executable), ['--qa-keys', '--profile', root], { stdio: 'inherit', windowsHide: true, timeout: 300000 });
  if (keys.status !== 0) throw new Error('Native key generation failed: ' + keys.status);
  const publicKeys = ['id_ed25519', 'id_ed25519_encrypted', 'id_rsa'].map(name => fs.readFileSync(path.join(root, name + '.pub'), 'utf8'));
  const fixture = createFixture({ publicKeys, debug: process.env.JAYXTERM_SSH_DEBUG ? console.log : undefined });
  fixture.files.set('/home/jay/stalled.txt', Buffer.from('never delivered'));
  fixture.stalledReads.add('/home/jay/stalled.txt');
  await new Promise(resolve => fixture.server.listen(0, '127.0.0.1', resolve));
  try {
    const child = spawn(path.resolve(executable), ['--verify', String(fixture.server.address().port), '--profile', root], { stdio: 'inherit', windowsHide: true });
    const timeout = setTimeout(() => child.kill(), 120000);
    const code = await new Promise((resolve, reject) => { child.on('exit', resolve); child.on('error', reject); });
    clearTimeout(timeout);
    if (code !== 0) throw new Error('Rust integration check failed: ' + code);
    const report = JSON.parse(fs.readFileSync(path.join(root, 'verification.json'), 'utf8'));
    if (report.result !== 'pass' || !fixture.sizes.some(s => s.cols === 132 && s.rows === 43)) throw new Error('Missing successful checks or PTY resize');
    console.log('Verification report: ' + path.join(root, 'verification.json'));
  } finally { fixture.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
