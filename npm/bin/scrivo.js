#!/usr/bin/env node
// Launcher shim: exec the native scrivo binary that install.js downloaded.
'use strict';

const { spawnSync } = require('child_process');
const path = require('path');
const fs = require('fs');

const name = process.platform === 'win32' ? 'scrivo-native.exe' : 'scrivo-native';
const bin = path.join(__dirname, name);

if (!fs.existsSync(bin)) {
  console.error(
    "scrivo: native binary not found. Reinstall the package (e.g. 'npm rebuild scrivo' " +
      "or reinstall globally) so the postinstall step can download it."
  );
  process.exit(1);
}

const res = spawnSync(bin, process.argv.slice(2), { stdio: 'inherit' });
if (res.error) {
  console.error('scrivo: ' + res.error.message);
  process.exit(1);
}
process.exit(res.status === null ? 1 : res.status);
