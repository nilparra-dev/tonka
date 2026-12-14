#!/usr/bin/env node
'use strict';

const { spawnSync } = require('node:child_process');
const path = require('node:path');
const { version, optionalDependencies } = require('./package.json');

function fail(message) {
  console.error(`tonka: ${message}`);
  process.exit(1);
}

const linux = process.platform === 'linux';
const target = `${process.platform}-${process.arch}${linux ? '-gnu' : ''}`;
const name = `@udyat/tonka-${target}`;
if (!optionalDependencies[name] || (linux && !process.report.getReport().header.glibcVersionRuntime)) {
  fail(`Unsupported platform: ${process.platform} ${process.arch}. Tonka supports x64 and arm64 on macOS, Windows and Linux with glibc.`);
}

let manifest;
try {
  manifest = require.resolve(`${name}/package.json`);
} catch (error) {
  if (error.code !== 'MODULE_NOT_FOUND') throw error;
  fail(`Missing ${name}@${version}. Reinstall @udyat/tonka@${version} with optional dependencies enabled.`);
}
if (require(manifest).version !== version) {
  fail(`Expected ${name}@${version}. Reinstall @udyat/tonka@${version}.`);
}

const binary = process.platform === 'win32' ? 'tonka.exe' : 'tonka';
const result = spawnSync(path.join(path.dirname(manifest), binary), process.argv.slice(2), {
  stdio: 'inherit',
});
if (result.error) fail(result.error.message);
if (result.signal) process.kill(process.pid, result.signal);
else process.exitCode = result.status;
