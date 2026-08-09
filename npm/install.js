#!/usr/bin/env node
// Postinstall: download the prebuilt scrivo binary for this platform from the
// matching GitHub release (tag v<package version>) and place it next to the
// launcher shim (bin/scrivo.js) as bin/scrivo-native.
'use strict';

const fs = require('fs');
const path = require('path');
const https = require('https');
const pkg = require('./package.json');

// Node platform-arch -> Rust target triple (must match the release asset names
// produced by .github/workflows/publish-all.yml).
const TARGETS = {
  'darwin-x64': 'x86_64-apple-darwin',
  'darwin-arm64': 'aarch64-apple-darwin',
  'linux-x64': 'x86_64-unknown-linux-gnu',
  'linux-arm64': 'aarch64-unknown-linux-gnu',
  'win32-x64': 'x86_64-pc-windows-msvc',
  'win32-arm64': 'aarch64-pc-windows-msvc',
};

const REPO = 'igarinpiano/scrivo';

function fail(msg) {
  console.error('scrivo install: ' + msg);
  process.exit(1);
}

const key = process.platform + '-' + process.arch;
const target = TARGETS[key];
if (!target) {
  fail(
    'unsupported platform ' + key + '. Prebuilt binaries exist for: ' +
      Object.keys(TARGETS).join(', ') + '.\n' +
      "  Alternatively install with 'cargo install scrivo' or build from source."
  );
}

const version = pkg.version;
// Windows の成果物は .exe が付く（publish-all.yml の Collect と合わせる）。
const exe = process.platform === 'win32' ? '.exe' : '';
const asset = 'scrivo-' + target + exe;
const url =
  'https://github.com/' + REPO + '/releases/download/v' + version + '/' + asset;

const outDir = path.join(__dirname, 'bin');
const out = path.join(outDir, 'scrivo-native' + exe);
fs.mkdirSync(outDir, { recursive: true });

function download(u, redirects, cb) {
  if (redirects > 10) return cb(new Error('too many redirects'));
  https
    .get(u, { headers: { 'User-Agent': 'scrivo-npm-installer' } }, (res) => {
      const code = res.statusCode;
      if ([301, 302, 303, 307, 308].includes(code) && res.headers.location) {
        res.resume();
        return download(res.headers.location, redirects + 1, cb);
      }
      if (code !== 200) {
        res.resume();
        return cb(new Error('HTTP ' + code + ' for ' + u));
      }
      const tmp = out + '.download';
      const file = fs.createWriteStream(tmp);
      res.pipe(file);
      file.on('finish', () =>
        file.close(() => {
          try {
            fs.renameSync(tmp, out);
            fs.chmodSync(out, 0o755);
          } catch (e) {
            return cb(e);
          }
          cb(null);
        })
      );
      file.on('error', (e) => {
        try {
          fs.unlinkSync(tmp);
        } catch (_) {}
        cb(e);
      });
    })
    .on('error', cb);
}

console.log('scrivo: downloading ' + asset + ' v' + version + ' ...');
download(url, 0, (err) => {
  if (err) {
    fail(
      'could not download ' + url + '\n  ' + err.message + '\n' +
        '  (is there a GitHub release v' + version + ' with asset ' + asset + '?)'
    );
  }
  console.log('scrivo: installed native binary at ' + out);
});
