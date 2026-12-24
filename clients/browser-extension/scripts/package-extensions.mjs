#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
/**
 * Builds out-of-the-box unpacked browser extension bundles for Chrome/Edge/Brave
 * (`dist/chrome/`) and Firefox (`dist/firefox/`) from canonical sources (zero code fork),
 * then validates manifest schemas, referenced assets, zero competitor brands, and 2-mode switch.
 */

import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const EXT_DIR = path.resolve(__dirname, '..');
const DIST_DIR = path.join(EXT_DIR, 'dist');

const SHARED_DIRS = ['icons', 'popup', 'src'];
const BRAND_RE = /\b(clash|shadowrocket|surge|sing-box|singbox|v2ray)\b/i;
const EMOJI_RE = /[\p{Extended_Pictographic}\u{1F1E6}-\u{1F1FF}\u{FE0F}]/gu;

function copyDirRecursive(srcDir, dstDir) {
  fs.mkdirSync(dstDir, { recursive: true });
  for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
    const srcPath = path.join(srcDir, entry.name);
    const dstPath = path.join(dstDir, entry.name);
    if (entry.isDirectory()) {
      copyDirRecursive(srcPath, dstPath);
    } else if (entry.isFile()) {
      fs.copyFileSync(srcPath, dstPath);
    }
  }
}

function collectFiles(rootDir) {
  const out = [];
  for (const entry of fs.readdirSync(rootDir, { withFileTypes: true })) {
    const full = path.join(rootDir, entry.name);
    if (entry.isDirectory()) {
      out.push(...collectFiles(full));
    } else if (entry.isFile()) {
      out.push(full);
    }
  }
  return out;
}

function assertFileExists(baseDir, relPath, label) {
  const target = path.join(baseDir, relPath);
  assert.ok(fs.existsSync(target) && fs.statSync(target).isFile(), `${label}: missing referenced file ${relPath}`);
}

function validatePackage(targetName, pkgDir) {
  const manifestPath = path.join(pkgDir, 'manifest.json');
  assert.ok(fs.existsSync(manifestPath), `${targetName}: missing manifest.json`);
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));

  assert.equal(manifest.manifest_version, 3, `${targetName}: manifest_version must be 3`);
  assert.equal(manifest.name, 'flx', `${targetName}: name must be flx`);
  assert.ok(manifest.action && manifest.action.default_popup, `${targetName}: missing action.default_popup`);
  assertFileExists(pkgDir, manifest.action.default_popup, targetName);

  for (const iconRel of Object.values(manifest.icons || {})) {
    assertFileExists(pkgDir, iconRel, targetName);
  }
  if (manifest.action.default_icon) {
    for (const iconRel of Object.values(manifest.action.default_icon)) {
      assertFileExists(pkgDir, iconRel, targetName);
    }
  }

  if (targetName === 'chrome') {
    assert.ok(manifest.background && manifest.background.service_worker, 'chrome: missing background.service_worker');
    assertFileExists(pkgDir, manifest.background.service_worker, targetName);
    for (const perm of ['proxy', 'contextMenus', 'storage', 'nativeMessaging', 'tabs']) {
      assert.ok(manifest.permissions.includes(perm), `chrome: missing permission ${perm}`);
    }
  } else if (targetName === 'firefox') {
    assert.ok(manifest.background && Array.isArray(manifest.background.scripts), 'firefox: missing background.scripts');
    for (const scriptRel of manifest.background.scripts) {
      assertFileExists(pkgDir, scriptRel, targetName);
    }
    assert.ok(
      manifest.browser_specific_settings && manifest.browser_specific_settings.gecko && manifest.browser_specific_settings.gecko.id,
      'firefox: missing gecko id'
    );
  }

  // Verify 2-state routing mode switch (rule | global) in popup/popup.js
  const popupJs = fs.readFileSync(path.join(pkgDir, 'popup/popup.js'), 'utf8');
  assert.ok(popupJs.includes("'rule'") && popupJs.includes("'global'"), `${targetName}: popup.js missing rule/global modes`);
  assert.ok(!popupJs.includes("['rule', 'global', 'direct']"), `${targetName}: popup.js must use 2-state rule|global switch`);

  // Verify zero competitor names & zero emoji across all packaged files
  const files = collectFiles(pkgDir);
  let totalBytes = 0;
  for (const f of files) {
    totalBytes += fs.statSync(f).size;
    if (f.endsWith('.png')) continue;
    const text = fs.readFileSync(f, 'utf8');
    const rel = path.relative(pkgDir, f);
    const emojiMatch = text.match(EMOJI_RE);
    assert.equal(emojiMatch, null, `${targetName}: emoji found in ${rel}`);
    if (rel === 'manifest.json' || rel === 'src/i18n.js' || rel === 'popup/popup.html') {
      const brandMatch = text.match(BRAND_RE);
      assert.equal(brandMatch, null, `${targetName}: forbidden external brand in ${rel}: ${brandMatch}`);
    }
  }

  return {
    target: targetName,
    dir: pkgDir,
    version: manifest.version,
    fileCount: files.length,
    totalBytes
  };
}

function buildTarget(targetName, manifestSrcName) {
  const targetDir = path.join(DIST_DIR, targetName);
  fs.rmSync(targetDir, { recursive: true, force: true });
  fs.mkdirSync(targetDir, { recursive: true });

  const srcManifest = path.join(EXT_DIR, manifestSrcName);
  const manifestObj = JSON.parse(fs.readFileSync(srcManifest, 'utf8'));
  fs.writeFileSync(path.join(targetDir, 'manifest.json'), JSON.stringify(manifestObj, null, 2) + '\n', 'utf8');

  for (const dir of SHARED_DIRS) {
    copyDirRecursive(path.join(EXT_DIR, dir), path.join(targetDir, dir));
  }

  return validatePackage(targetName, targetDir);
}

function main() {
  const chromeResult = buildTarget('chrome', 'manifest.chrome.json');
  const firefoxResult = buildTarget('firefox', 'manifest.firefox.json');

  const summary = {
    ok: true,
    packages: [chromeResult, firefoxResult],
    checks: ['manifest_v3', 'asset_integrity', 'zero_competitor_brands', 'zero_emoji', 'two_state_rule_global_mode']
  };
  console.log(JSON.stringify(summary, null, 2));
}

main();
