#!/usr/bin/env node
/**
 * flx Design System & Prototype Automated 7-Gate Verification Suite
 * Zero external dependencies: uses Node built-ins + local Headless Chrome over CDP.
 *
 * Gates:
 *   1. Zero Emoji Scan (design/ and docs/design/)
 *   2. ES2017 Syntax Gate (design/**\/*.js + inline <script> in design/**\/*.html) + CSS Logical-Properties & Zero-Infinite Scan
 *   3. Multi-Form-Factor & Multi-Language Overflow (zh-Hans, en, de, ar RTL), Ergonomics (incl. TV Light/Warm-Paper Elevation) & 6-Theme Atomic Switching
 *   4. Behavioral Render-Level i18n Probe (Dual-Layer Kernel Envelope / Triplet)
 *   5. Three-Layer Zero-Flicker Gate (MutationObserver=0, Quiescent Animations=0, 3s Pixel Diff=0.0000% across all 5 solid themes)
 *   6. Real Headless Screenshot Evidence (design/evidence/, total < 1.5 MB, incl. midnight/warm-paper/high-contrast)
 *   7. WCAG Mathematical Contrast Gate (parses design/tokens/tokens.json directly for all 5 solid themes)
 */

import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import zlib from 'node:zlib';
import os from 'node:os';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..', '..');
const DESIGN_DIR = path.join(REPO_ROOT, 'design');
const DOCS_DESIGN_DIR = path.join(REPO_ROOT, 'docs', 'design');
const EVIDENCE_DIR = path.join(DESIGN_DIR, 'evidence');

const CHROME_CANDIDATES = [
  process.env.CHROME_PATH,
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Chromium.app/Contents/MacOS/Chromium',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
  '/usr/bin/chromium-browser'
].filter(Boolean);

function findChrome() {
  for (const p of CHROME_CANDIDATES) {
    if (fs.existsSync(p)) return p;
  }
  throw new Error('Headless Chrome/Chromium binary not found. Set CHROME_PATH.');
}

function walkFiles(dir, exts) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith('.')) continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...walkFiles(full, exts));
    } else if (!exts || exts.includes(path.extname(entry.name).toLowerCase())) {
      out.push(full);
    }
  }
  return out;
}

/* ==========================================================================
   Pure Node PNG Decoder & Pixel Diff (Supports Filter Types 0..4, 8-bit RGB/RGBA)
   ========================================================================== */

function paethPredictor(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

function decodePngToRgba(buf) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  if (!buf.subarray(0, 8).equals(sig)) {
    throw new Error('Invalid PNG signature');
  }
  let offset = 8;
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  const idatChunks = [];

  while (offset < buf.length) {
    const length = buf.readUInt32BE(offset);
    const type = buf.subarray(offset + 4, offset + 8).toString('ascii');
    const data = buf.subarray(offset + 8, offset + 8 + length);
    offset += 12 + length;

    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      bitDepth = data[8];
      colorType = data[9];
    } else if (type === 'IDAT') {
      idatChunks.push(data);
    } else if (type === 'IEND') {
      break;
    }
  }

  if (bitDepth !== 8 || (colorType !== 6 && colorType !== 2)) {
    throw new Error(`Unsupported PNG format: bitDepth=${bitDepth}, colorType=${colorType}`);
  }
  const bpp = colorType === 6 ? 4 : 3;
  const stride = width * bpp;
  const raw = zlib.inflateSync(Buffer.concat(idatChunks));
  const recon = Buffer.alloc(height * stride);

  let inPos = 0;
  for (let y = 0; y < height; y += 1) {
    const filter = raw[inPos++];
    const rowStart = y * stride;
    for (let x = 0; x < stride; x += 1) {
      const byte = raw[inPos++];
      const a = x >= bpp ? recon[rowStart + x - bpp] : 0;
      const b = y > 0 ? recon[rowStart - stride + x] : 0;
      const c = (x >= bpp && y > 0) ? recon[rowStart - stride + x - bpp] : 0;
      let val = byte;
      if (filter === 1) val = (byte + a) & 0xff;
      else if (filter === 2) val = (byte + b) & 0xff;
      else if (filter === 3) val = (byte + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) val = (byte + paethPredictor(a, b, c)) & 0xff;
      recon[rowStart + x] = val;
    }
  }

  return { width, height, bpp, data: recon };
}

function diffPngBuffers(bufA, bufB) {
  const a = decodePngToRgba(bufA);
  const b = decodePngToRgba(bufB);
  if (a.width !== b.width || a.height !== b.height || a.bpp !== b.bpp) {
    return {
      totalPixels: Math.max(a.width * a.height, b.width * b.height),
      diffPixels: Math.max(a.width * a.height, b.width * b.height),
      diffRatio: 1
    };
  }
  const totalPixels = a.width * a.height;
  let diffPixels = 0;
  for (let i = 0; i < a.data.length; i += a.bpp) {
    let same = true;
    for (let k = 0; k < a.bpp; k += 1) {
      if (a.data[i + k] !== b.data[i + k]) {
        same = false;
        break;
      }
    }
    if (!same) diffPixels += 1;
  }
  return {
    totalPixels,
    diffPixels,
    diffRatio: totalPixels > 0 ? diffPixels / totalPixels : 0
  };
}

/* ==========================================================================
   Minimal Local Static HTTP Server
   ========================================================================== */

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png'
};

function startStaticServer(rootDir) {
  return new Promise((resolve, reject) => {
    const server = http.createServer((req, res) => {
      const urlPath = (req.url || '/').split('?')[0];
      const safeRel = path.normalize(urlPath).replace(/^(\.\.(\/|\\|$))+/, '');
      const fullPath = path.join(rootDir, safeRel === '/' ? 'prototype/index.html' : safeRel);
      if (!fullPath.startsWith(rootDir) || !fs.existsSync(fullPath) || fs.statSync(fullPath).isDirectory()) {
        res.writeHead(404);
        res.end('Not found');
        return;
      }
      const ext = path.extname(fullPath).toLowerCase();
      res.writeHead(200, { 'Content-Type': MIME[ext] || 'application/octet-stream' });
      fs.createReadStream(fullPath).pipe(res);
    });
    server.on('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const addr = server.address();
      resolve({ server, baseUrl: `http://127.0.0.1:${addr.port}` });
    });
  });
}

/* ==========================================================================
   Minimal Zero-Dependency Headless Chrome CDP Client
   ========================================================================== */

class CdpClient {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.nextId = 1;
    this.pending = new Map();
    this.eventWaiters = [];
  }

  connect() {
    return new Promise((resolve, reject) => {
      this.ws = new WebSocket(this.wsUrl);
      this.ws.addEventListener('open', () => resolve());
      this.ws.addEventListener('error', (err) => reject(err));
      this.ws.addEventListener('message', (ev) => {
        const msg = JSON.parse(String(ev.data));
        if (msg.id && this.pending.has(msg.id)) {
          const { resolve: res, reject: rej } = this.pending.get(msg.id);
          this.pending.delete(msg.id);
          if (msg.error) rej(new Error(`CDP error ${msg.error.code}: ${msg.error.message}`));
          else res(msg.result);
        } else if (msg.method) {
          for (let i = this.eventWaiters.length - 1; i >= 0; i -= 1) {
            const w = this.eventWaiters[i];
            if (w.method === msg.method && (!w.sessionId || w.sessionId === msg.sessionId)) {
              this.eventWaiters.splice(i, 1);
              w.resolve(msg.params);
            }
          }
        }
      });
    });
  }

  send(method, params = {}, sessionId = undefined) {
    const id = this.nextId++;
    const payload = { id, method, params };
    if (sessionId) payload.sessionId = sessionId;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify(payload));
    });
  }

  waitEvent(method, sessionId, timeoutMs = 10000) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        reject(new Error(`Timed out waiting for CDP event ${method}`));
      }, timeoutMs);
      this.eventWaiters.push({
        method,
        sessionId,
        resolve: (params) => {
          clearTimeout(timer);
          resolve(params);
        }
      });
    });
  }

  close() {
    if (this.ws) {
      try { this.ws.close(); } catch {}
    }
  }
}

async function launchChrome() {
  const chromeBin = findChrome();
  const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'flx-chrome-verify-'));
  const proc = spawn(chromeBin, [
    '--headless=new',
    '--disable-gpu',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-extensions',
    '--disable-background-networking',
    '--disable-sync',
    '--hide-scrollbars',
    '--mute-audio',
    `--user-data-dir=${userDataDir}`,
    '--remote-debugging-port=0',
    'about:blank'
  ], { stdio: ['ignore', 'pipe', 'pipe'] });

  const wsUrl = await new Promise((resolve, reject) => {
    let stderr = '';
    const timer = setTimeout(() => {
      proc.kill('SIGKILL');
      reject(new Error(`Chrome startup timeout: ${stderr}`));
    }, 12000);
    proc.stderr.on('data', (chunk) => {
      stderr += chunk.toString();
      const m = stderr.match(/ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser\/[^\s]+/);
      if (m) {
        clearTimeout(timer);
        resolve(m[0]);
      }
    });
    proc.on('exit', (code) => {
      clearTimeout(timer);
      reject(new Error(`Chrome exited prematurely (${code}): ${stderr}`));
    });
  });

  const cdp = new CdpClient(wsUrl);
  await cdp.connect();

  const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
  await cdp.send('Page.enable', {}, sessionId);
  await cdp.send('Runtime.enable', {}, sessionId);
  await cdp.send('DOM.enable', {}, sessionId);

  return {
    cdp,
    sessionId,
    async setViewport(width, height, deviceScaleFactor = 1) {
      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width,
        height,
        deviceScaleFactor,
        mobile: width <= 430
      }, sessionId);
    },
    async emulateColorScheme(scheme) {
      await cdp.send('Emulation.setEmulatedMedia', {
        features: [{ name: 'prefers-color-scheme', value: scheme }]
      }, sessionId);
    },
    async navigate(url) {
      const loadDone = cdp.waitEvent('Page.loadEventFired', sessionId, 12000);
      await cdp.send('Page.navigate', { url }, sessionId);
      await loadDone;
      await sleep(220);
    },
    async evalJs(expression) {
      const res = await cdp.send('Runtime.evaluate', {
        expression,
        awaitPromise: true,
        returnByValue: true
      }, sessionId);
      if (res.exceptionDetails) {
        const msg = res.exceptionDetails.exception
          ? res.exceptionDetails.exception.description
          : res.exceptionDetails.text;
        throw new Error(`Page eval error: ${msg}`);
      }
      return res.result ? res.result.value : undefined;
    },
    async screenshotPng() {
      const res = await cdp.send('Page.captureScreenshot', {
        format: 'png',
        fromSurface: true
      }, sessionId);
      return Buffer.from(res.data, 'base64');
    },
    async pressKey(key, modifiers = 0) {
      const keyDefs = {
        ArrowRight: { code: 'ArrowRight', keyCode: 39 },
        ArrowLeft: { code: 'ArrowLeft', keyCode: 37 },
        ArrowDown: { code: 'ArrowDown', keyCode: 40 },
        ArrowUp: { code: 'ArrowUp', keyCode: 38 },
        Enter: { code: 'Enter', keyCode: 13 },
        '\\': { code: 'Backslash', keyCode: 220 }
      };
      const def = keyDefs[key] || { code: key, keyCode: 0 };
      await cdp.send('Input.dispatchKeyEvent', {
        type: 'keyDown',
        key,
        code: def.code,
        windowsVirtualKeyCode: def.keyCode,
        modifiers
      }, sessionId);
      await cdp.send('Input.dispatchKeyEvent', {
        type: 'keyUp',
        key,
        code: def.code,
        windowsVirtualKeyCode: def.keyCode,
        modifiers
      }, sessionId);
    },
    async close() {
      cdp.close();
      proc.kill('SIGTERM');
      await sleep(200);
      if (!proc.killed) proc.kill('SIGKILL');
      try {
        fs.rmSync(userDataDir, { recursive: true, force: true });
      } catch {}
    }
  };
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/* ==========================================================================
   Gate 1 — Zero Emoji Scan
   ========================================================================== */

function runGate1ZeroEmoji() {
  const files = [
    ...walkFiles(DESIGN_DIR, ['.html', '.css', '.js', '.mjs', '.json', '.md']),
    ...walkFiles(DOCS_DESIGN_DIR, ['.md'])
  ];
  const emojiRe = /[\p{Extended_Pictographic}\u{1F1E6}-\u{1F1FF}\u{FE0F}]/gu;
  const violations = [];

  for (const file of files) {
    const content = fs.readFileSync(file, 'utf8');
    const lines = content.split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      const matches = lines[i].match(emojiRe);
      if (matches) {
        violations.push({
          file: path.relative(REPO_ROOT, file),
          line: i + 1,
          chars: matches
        });
      }
    }
  }

  return {
    name: 'Gate 1: Zero Emoji Scan',
    passed: violations.length === 0,
    filesScanned: files.length,
    violations
  };
}

/* ==========================================================================
   Gate 2 — ES2017 Syntax Gate + CSS Physical-Property & Zero-Infinite Scan
   ========================================================================== */

function stripJsCommentsAndStrings(src) {
  let out = '';
  let i = 0;
  const n = src.length;
  while (i < n) {
    const ch = src[i];
    const next = src[i + 1];
    if (ch === '/' && next === '/') {
      while (i < n && src[i] !== '\n') i += 1;
    } else if (ch === '/' && next === '*') {
      i += 2;
      while (i < n && !(src[i] === '*' && src[i + 1] === '/')) {
        if (src[i] === '\n') out += '\n';
        i += 1;
      }
      i += 2;
    } else if (ch === '\'' || ch === '"' || ch === '`') {
      const q = ch;
      out += ' ';
      i += 1;
      while (i < n && src[i] !== q) {
        if (src[i] === '\\') i += 2;
        else {
          if (src[i] === '\n') out += '\n';
          i += 1;
        }
      }
      i += 1;
    } else {
      out += ch;
      i += 1;
    }
  }
  return out;
}

function runGate2SyntaxAndCss() {
  const jsFiles = walkFiles(DESIGN_DIR, ['.js']);
  const htmlFiles = walkFiles(DESIGN_DIR, ['.html']);
  const jsViolations = [];
  let inlineScriptsScanned = 0;

  for (const file of jsFiles) {
    const src = fs.readFileSync(file, 'utf8');
    const stripped = stripJsCommentsAndStrings(src);
    const lines = stripped.split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      if (lines[i].includes('??') || lines[i].includes('?.')) {
        jsViolations.push({
          file: path.relative(REPO_ROOT, file),
          line: i + 1,
          snippet: lines[i].trim()
        });
      }
    }
  }

  /* Scan inline <script> blocks inside HTML files for ES2017 compliance */
  const inlineScriptRe = /<script\b(?![^>]*\bsrc\s*=)[^>]*>([\s\S]*?)<\/script>/gi;
  for (const file of htmlFiles) {
    const html = fs.readFileSync(file, 'utf8');
    let match;
    while ((match = inlineScriptRe.exec(html)) !== null) {
      inlineScriptsScanned += 1;
      const prefixLines = html.slice(0, match.index).split('\n').length;
      const stripped = stripJsCommentsAndStrings(match[1]);
      const lines = stripped.split('\n');
      for (let i = 0; i < lines.length; i += 1) {
        if (lines[i].includes('??') || lines[i].includes('?.')) {
          jsViolations.push({
            file: `${path.relative(REPO_ROOT, file)} (inline <script>)`,
            line: prefixLines + i,
            snippet: lines[i].trim()
          });
        }
      }
    }
  }

  const cssFiles = walkFiles(DESIGN_DIR, ['.css']);
  const physicalRe = /(?:^|[;{\s])(margin-left|margin-right|padding-left|padding-right|border-left|border-right|left|right)\s*:/i;
  const infiniteRe = /\binfinite\b/i;
  const cssViolations = [];

  for (const file of cssFiles) {
    const src = fs.readFileSync(file, 'utf8');
    const lines = src.split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      const trimmed = line.trim();
      if (trimmed.startsWith('/*') || trimmed.startsWith('*')) continue;
      if (physicalRe.test(line) && !/\/\*\s*physical-ok:/i.test(line)) {
        cssViolations.push({
          type: 'physical-css-property',
          file: path.relative(REPO_ROOT, file),
          line: i + 1,
          snippet: trimmed
        });
      }
      if (infiniteRe.test(line)) {
        cssViolations.push({
          type: 'infinite-animation',
          file: path.relative(REPO_ROOT, file),
          line: i + 1,
          snippet: trimmed
        });
      }
    }
    /* Ensure no global * transition on background-color / color */
    if (/\*\s*\{[^}]*transition\s*:[^}]*(background|color)/i.test(src)) {
      cssViolations.push({
        type: 'global-theme-transition',
        file: path.relative(REPO_ROOT, file),
        line: 1,
        snippet: 'Global * transition on background/color forbidden'
      });
    }
  }

  return {
    name: 'Gate 2: ES2017 Syntax (JS + HTML Inline Scripts) + CSS Logical Properties & Zero-Infinite Scan',
    passed: jsViolations.length === 0 && cssViolations.length === 0,
    jsFilesScanned: jsFiles.length,
    htmlFilesScanned: htmlFiles.length,
    inlineScriptsScanned,
    cssFilesScanned: cssFiles.length,
    jsViolations,
    cssViolations
  };
}

/* ==========================================================================
   Gate 3 — Multi-Form-Factor & Multi-Language Overflow, RTL, Ergonomics & Theme
   ========================================================================== */

async function runGate3LayoutAndTheme(browser, baseUrl) {
  const formFactors = [
    { ff: 'desktop', width: 1440, height: 900 },
    { ff: 'router-compact', width: 800, height: 640 },
    { ff: 'extension', width: 360, height: 520 },
    { ff: 'mobile', width: 390, height: 844 },
    { ff: 'tv', width: 1920, height: 1080 }
  ];
  const locales = ['zh-Hans', 'en', 'de', 'ar'];
  const failures = [];
  let checksRun = 0;

  for (const spec of formFactors) {
    await browser.setViewport(spec.width, spec.height, 1);
    for (const loc of locales) {
      const insp = spec.ff === 'desktop' ? '&inspector=1&tab=leases' : '';
      const url = `${baseUrl}/prototype/index.html?stage=pure&ff=${spec.ff}&lang=${loc}&theme=dark${insp}`;
      await browser.navigate(url);
      checksRun += 1;

      const metrics = await browser.evalJs(`(() => {
        const doc = document.documentElement;
        const body = document.body;
        const selects = document.querySelectorAll('select').length;
        const techEls = Array.from(document.querySelectorAll('[data-tech-field="1"]'));
        const badTech = [];
        for (const el of techEls) {
          const style = getComputedStyle(el);
          if (style.display === 'none' || el.offsetParent === null) continue;
          if (el.getAttribute('dir') !== 'ltr' || style.unicodeBidi !== 'isolate') {
            badTech.push({
              text: (el.textContent || '').trim().slice(0, 32),
              dir: el.getAttribute('dir'),
              bidi: style.unicodeBidi
            });
          }
        }
        return {
          scrollWidth: doc.scrollWidth,
          clientWidth: doc.clientWidth,
          bodyScrollWidth: body.scrollWidth,
          dir: doc.dir,
          selects,
          badTech
        };
      })()`);

      if (metrics.scrollWidth !== metrics.clientWidth || metrics.bodyScrollWidth > metrics.clientWidth) {
        failures.push(`Overflow in ${spec.ff}/${loc}: scrollWidth=${metrics.scrollWidth}, clientWidth=${metrics.clientWidth}, body=${metrics.bodyScrollWidth}`);
      }
      const expectedDir = loc === 'ar' ? 'rtl' : 'ltr';
      if (metrics.dir !== expectedDir) {
        failures.push(`Dir mismatch in ${spec.ff}/${loc}: got ${metrics.dir}, expected ${expectedDir}`);
      }
      if (metrics.selects !== 0) {
        failures.push(`Native <select> found in ${spec.ff}/${loc}: count=${metrics.selects}`);
      }
      if (loc === 'ar' && metrics.badTech.length > 0) {
        failures.push(`RTL tech-field isolation failed in ${spec.ff}/ar: ${JSON.stringify(metrics.badTech)}`);
      }
    }
  }

  /* Mobile ergonomics: inputs >= 16px, interactive targets >= 44px */
  await browser.setViewport(390, 844, 1);
  await browser.navigate(`${baseUrl}/prototype/index.html?stage=pure&ff=mobile&lang=zh-Hans&theme=dark`);
  await browser.evalJs(`(() => {
    const nodesBtn = document.querySelector('.mob-nav-nodes');
    if (nodesBtn) nodesBtn.click();
  })()`);
  await sleep(160);
  const mobileCheck = await browser.evalJs(`(() => {
    const input = document.querySelector('.node-filter-input');
    const fontSize = input ? parseFloat(getComputedStyle(input).fontSize) : 0;
    const navBtns = Array.from(document.querySelectorAll('.mobile-nav-btn'));
    const minNavH = Math.min(...navBtns.map((b) => b.getBoundingClientRect().height));
    return { fontSize, minNavH };
  })()`);
  if (mobileCheck.fontSize < 16) {
    failures.push(`Mobile input fontSize < 16px: got ${mobileCheck.fontSize}`);
  }
  if (mobileCheck.minNavH < 44) {
    failures.push(`Mobile touch target < 44px: got ${mobileCheck.minNavH}`);
  }

  /* TV 10-foot ergonomics: 0px hairlines + 3px accent focus ring + real D-pad navigation */
  await browser.setViewport(1920, 1080, 1);
  await browser.navigate(`${baseUrl}/prototype/index.html?stage=pure&ff=tv&lang=en&theme=dark`);
  await browser.evalJs(`window.__FLX_TEST_API__.focusTvIndex(0)`);
  await browser.pressKey('ArrowDown');
  await sleep(180);
  const tvCheck = await browser.evalJs(`(() => {
    const hero = document.querySelector('.tv-hero-panel');
    const tile = document.querySelector('.tv-exit-tile');
    const focused = document.querySelector('.tv-focusable.is-tv-focused');
    const bodyFs = parseFloat(getComputedStyle(document.body).fontSize);
    return {
      heroBorder: hero ? getComputedStyle(hero).borderTopWidth : 'missing',
      tileBorder: tile ? getComputedStyle(tile).borderTopWidth : 'missing',
      focusedIdx: focused ? focused.getAttribute('data-tv-idx') : null,
      outlineWidth: focused ? getComputedStyle(focused).outlineWidth : null,
      bodyFs
    };
  })()`);
  if (tvCheck.heroBorder !== '0px' || tvCheck.tileBorder !== '0px') {
    failures.push(`TV must drop 1px hairlines: hero=${tvCheck.heroBorder}, tile=${tvCheck.tileBorder}`);
  }
  if (tvCheck.focusedIdx !== '1' || tvCheck.outlineWidth !== '3px') {
    failures.push(`TV D-pad focus check failed: idx=${tvCheck.focusedIdx}, outline=${tvCheck.outlineWidth}`);
  }
  if (tvCheck.bodyFs < 24) {
    failures.push(`TV body font size < 24px: got ${tvCheck.bodyFs}`);
  }

  /* TV 10-foot Light & Warm-Paper tonal surface elevation distinction (clear 3m hierarchy without 1px hairlines) */
  for (const tvTheme of ['light', 'warm-paper']) {
    await browser.navigate(`${baseUrl}/prototype/index.html?stage=pure&ff=tv&lang=en&theme=${tvTheme}`);
    const tvElev = await browser.evalJs(`(() => {
      const canvasBg = getComputedStyle(document.body).backgroundColor;
      const hero = document.querySelector('.tv-hero-panel');
      const selectedTile = document.querySelector('.tv-exit-tile.is-selected');
      return {
        canvasBg,
        heroBg: hero ? getComputedStyle(hero).backgroundColor : '',
        heroBorder: hero ? getComputedStyle(hero).borderTopWidth : '',
        selectedBg: selectedTile ? getComputedStyle(selectedTile).backgroundColor : ''
      };
    })()`);
    if (tvElev.heroBorder !== '0px' || tvElev.canvasBg === tvElev.heroBg || tvElev.heroBg === tvElev.selectedBg) {
      failures.push(`TV ${tvTheme} tonal surface elevation not distinct: ${JSON.stringify(tvElev)}`);
    }
  }

  /* Six-Theme Engine (System / Light / Dark / Midnight / Warm Paper / High Contrast) + Atomic Focus/Scroll Preservation */
  await browser.setViewport(1440, 900, 1);
  await browser.emulateColorScheme('dark');
  await browser.navigate(`${baseUrl}/prototype/index.html?stage=pure&ff=desktop&lang=zh-Hans&theme=system&inspector=1&tab=nodes`);
  const sysDark = await browser.evalJs(`({
    mode: document.documentElement.getAttribute('data-theme-mode'),
    theme: document.documentElement.getAttribute('data-theme'),
    scheme: document.documentElement.style.colorScheme,
    bg: getComputedStyle(document.body).backgroundColor
  })`);
  if (sysDark.mode !== 'system' || sysDark.theme !== 'dark' || sysDark.scheme !== 'dark' || sysDark.bg !== 'rgb(17, 19, 22)') {
    failures.push(`System-Dark theme mismatch: ${JSON.stringify(sysDark)}`);
  }

  /* Focus visible inspector filter input, flip atomically across all 5 solid themes, confirm focus, scroll, exact RGB, colorScheme & 0 DOM rebuilds */
  const expectedThemes = [
    { id: 'light', bg: 'rgb(255, 255, 255)', scheme: 'light' },
    { id: 'dark', bg: 'rgb(17, 19, 22)', scheme: 'dark' },
    { id: 'midnight', bg: 'rgb(11, 16, 27)', scheme: 'dark' },
    { id: 'warm-paper', bg: 'rgb(247, 244, 238)', scheme: 'light' },
    { id: 'high-contrast', bg: 'rgb(0, 0, 0)', scheme: 'dark' }
  ];
  const multiAtomic = await browser.evalJs(`((expected) => {
    const inp = document.querySelector('.app-inspector .node-filter-input');
    const scroller = document.querySelector('.app-inspector .inspector-body');
    const railRef = document.querySelector('.app-rail');
    if (scroller) scroller.scrollTop = 24;
    inp.focus();
    const beforeScroll = scroller ? scroller.scrollTop : 0;
    const steps = [];
    for (const exp of expected) {
      window.__FLX_TEST_API__.setThemeMode(exp.id);
      const runningAnims = (document.getAnimations ? document.getAnimations() : []).filter((a) => a.playState === 'running').length;
      steps.push({
        id: exp.id,
        mode: document.documentElement.getAttribute('data-theme-mode'),
        theme: document.documentElement.getAttribute('data-theme'),
        scheme: document.documentElement.style.colorScheme,
        bg: getComputedStyle(document.body).backgroundColor,
        stillFocused: document.activeElement === inp,
        scrollPreserved: (scroller ? scroller.scrollTop : 0) === beforeScroll,
        sameDomShell: document.querySelector('.app-rail') === railRef,
        runningAnims
      });
    }
    return steps;
  })(${JSON.stringify(expectedThemes)})`);

  for (let i = 0; i < expectedThemes.length; i += 1) {
    const exp = expectedThemes[i];
    const got = multiAtomic[i];
    if (!got || !got.stillFocused || !got.scrollPreserved || !got.sameDomShell || got.mode !== exp.id || got.theme !== exp.id || got.scheme !== exp.scheme || got.bg !== exp.bg || got.runningAnims !== 0) {
      failures.push(`Atomic 6-theme switch failed for ${exp.id}: ${JSON.stringify(got)}`);
    }
  }

  /* Verify 6-theme frosted-glass popover renders all 6 choices */
  const themePopCheck = await browser.evalJs(`(() => {
    window.__FLX_TEST_API__.openThemePopover();
    const ids = Array.from(document.querySelectorAll('.popover-option')).map((el) => el.getAttribute('data-opt-id'));
    window.__FLX_TEST_API__.closePopover();
    return ids;
  })()`);
  const expectedIds = ['system', 'light', 'dark', 'midnight', 'warm-paper', 'high-contrast'];
  if (JSON.stringify(themePopCheck) !== JSON.stringify(expectedIds)) {
    failures.push(`Theme popover options mismatch: got ${JSON.stringify(themePopCheck)}`);
  }

  await browser.evalJs(`window.__FLX_TEST_API__.setThemeMode('system')`);
  await browser.emulateColorScheme('light');
  await sleep(160);
  const sysLight = await browser.evalJs(`({
    mode: document.documentElement.getAttribute('data-theme-mode'),
    theme: document.documentElement.getAttribute('data-theme'),
    scheme: document.documentElement.style.colorScheme,
    bg: getComputedStyle(document.body).backgroundColor
  })`);
  if (sysLight.mode !== 'system' || sysLight.theme !== 'light' || sysLight.scheme !== 'light' || sysLight.bg !== 'rgb(255, 255, 255)') {
    failures.push(`System-Light live matchMedia mismatch: ${JSON.stringify(sysLight)}`);
  }

  /* Anti-Lost Language Popover: item #1 Follow System + native endonyms preserved */
  const langPopoverCheck = await browser.evalJs(`(() => {
    window.__FLX_TEST_API__.openLanguagePopover();
    const opts = Array.from(document.querySelectorAll('.popover-option')).map((el) => ({
      id: el.getAttribute('data-opt-id'),
      title: (el.querySelector('.popover-opt-title') || {}).textContent || ''
    }));
    window.__FLX_TEST_API__.closePopover();
    return {
      firstId: opts[0] ? opts[0].id : null,
      count: opts.length,
      hasJaEndonym: opts.some((o) => o.id === 'ja' && o.title === '\u65e5\u672c\u8a9e'),
      hasArEndonym: opts.some((o) => o.id === 'ar' && o.title === '\u0627\u0644\u0639\u0631\u0628\u064a\u0629'),
      hasDeEndonym: opts.some((o) => o.id === 'de' && o.title === 'Deutsch')
    };
  })()`);
  if (langPopoverCheck.firstId !== 'system' || !langPopoverCheck.hasJaEndonym || !langPopoverCheck.hasArEndonym || !langPopoverCheck.hasDeEndonym || langPopoverCheck.count < 30) {
    failures.push(`Anti-lost language popover failed: ${JSON.stringify(langPopoverCheck)}`);
  }

  return {
    name: 'Gate 3: Multi-Form-Factor & Multi-Language Overflow, RTL, Ergonomics & 6-Theme Atomic Switching',
    passed: failures.length === 0,
    matrixChecks: checksRun,
    themesVerified: 6,
    failures
  };
}

/* ==========================================================================
   Gate 4 — Behavioral Render-Level i18n Probe (Dual-Layer Envelope / Triplet)
   ========================================================================== */

async function runGate4I18nProbe(browser, baseUrl) {
  const failures = [];
  await browser.setViewport(1440, 900, 1);

  /* Probe 1: EN mode with live backend English Dual-Layer Envelope -> 0 CJK characters */
  await browser.navigate(`${baseUrl}/prototype/index.html?stage=pure&ff=desktop&lang=en&theme=dark&inspector=1&tab=route`);
  const enResult = await browser.evalJs(`(() => {
    window.__FLX_TEST_API__.ingestKernelEnvelope({
      code: 'route.probe_verified',
      facts: { host: 'api.anthropic.com', rtt_ms: 34, exit_iso: 'JP' },
      active_locale: 'en',
      message: {
        key: 'diag.verdict.ok',
        params: { host: 'api.anthropic.com', node: 'JP Tokyo', rtt: 34 },
        localized: 'Kernel verified clean route to api.anthropic.com via JP Tokyo (34 ms)'
      },
      next_action: {
        key: 'diag.action.healthy',
        params: {},
        localized: 'No action required; route stability confirmed'
      }
    }, 'diagnostics');

    const text = document.getElementById('flx-app').innerText || '';
    const cjkMatches = text.match(/[\\u4E00-\\u9FFF\\u3400-\\u4DBF\\u3000-\\u303F\\uFF00-\\uFFEF]/g) || [];
    return {
      hasVerbatimBackend: text.includes('Kernel verified clean route to api.anthropic.com via JP Tokyo (34 ms)'),
      cjkCount: cjkMatches.length,
      cjkSample: cjkMatches.slice(0, 10)
    };
  })()`);

  if (!enResult.hasVerbatimBackend) {
    failures.push('EN mode failed to render backend localized envelope text verbatim');
  }
  if (enResult.cjkCount !== 0) {
    failures.push(`EN mode leaked ${enResult.cjkCount} CJK chars: ${JSON.stringify(enResult.cjkSample)}`);
  }

  /* Probe 2: zh-Hans mode with sentinel backend Chinese Dual-Layer Envelope -> verbatim rendered, zero English sentence leakage */
  await browser.navigate(`${baseUrl}/prototype/index.html?stage=pure&ff=desktop&lang=zh-Hans&theme=dark&inspector=1&tab=route`);
  const zhResult = await browser.evalJs(`(() => {
    const sentinel = '\u5df2\u901a\u8fc7\u5b9a\u5236\u5185\u6838\u63a2\u9488\u9a8c\u8bc1\u94fe\u8def\u65e0\u4e22\u5305\uff0834 ms\uff09';
    const sentinelAction = '\u5185\u6838\u7b56\u7565\u4e00\u81f4\uff0c\u65e0\u9700\u4eba\u5de5\u5e72\u9884';
    window.__FLX_TEST_API__.ingestKernelEnvelope({
      code: 'route.probe_verified',
      facts: { host: 'api.anthropic.com', rtt_ms: 34, exit_iso: 'JP' },
      active_locale: 'zh-Hans',
      message: {
        key: 'diag.verdict.ok',
        params: { host: 'api.anthropic.com', node: 'JP Tokyo', rtt: 34 },
        localized: sentinel
      },
      next_action: {
        key: 'diag.action.healthy',
        params: {},
        localized: sentinelAction
      }
    }, 'diagnostics');

    const text = document.getElementById('flx-app').innerText || '';
    /* Check for unlocalized multi-word English UI sentences (3+ consecutive English words) */
    const englishSentences = text.match(/\\b[A-Z][a-z]{2,}\\s+[a-z]{2,}\\s+[a-z]{2,}\\b/g) || [];
    return {
      hasSentinel: text.includes(sentinel),
      hasSentinelAction: text.includes(sentinelAction),
      englishSentences
    };
  })()`);

  if (!zhResult.hasSentinel || !zhResult.hasSentinelAction) {
    failures.push(`zh-Hans mode overwrote or dropped backend localized envelope: ${JSON.stringify(zhResult)}`);
  }
  if (zhResult.englishSentences.length > 0) {
    failures.push(`zh-Hans mode leaked unlocalized English sentences: ${JSON.stringify(zhResult.englishSentences)}`);
  }

  return {
    name: 'Gate 4: Behavioral Render-Level i18n Probe',
    passed: failures.length === 0,
    enCjkCount: enResult.cjkCount,
    zhVerbatimRendered: zhResult.hasSentinel && zhResult.hasSentinelAction,
    failures
  };
}

/* ==========================================================================
   Gate 5 — Three-Layer Zero-Flicker Gate
   ========================================================================== */

async function runGate5ZeroFlicker(browser, baseUrl) {
  const failures = [];
  await browser.setViewport(1440, 900, 1);
  await browser.navigate(`${baseUrl}/prototype/index.html?stage=pure&ff=desktop&lang=zh-Hans&theme=dark&inspector=1&tab=leases`);
  await sleep(300);

  /* Layer 1: MutationObserver across two equivalent frames (both cached & forced-reconcile) */
  const mutationReport = await browser.evalJs(`(async () => {
    const target = document.getElementById('flx-app');
    let mutations = 0;
    const obs = new MutationObserver((records) => {
      mutations += records.length;
    });
    obs.observe(target, { childList: true, subtree: true, attributes: true, characterData: true });

    const snap = window.__FLX_TEST_API__.getState();
    window.__FLX_TEST_API__.applyStateFrame({ mode: snap.mode, nodeId: snap.nodeId, connected: snap.connected }, false);
    window.__FLX_TEST_API__.applyStateFrame({ mode: snap.mode, nodeId: snap.nodeId, connected: snap.connected }, true);

    await new Promise((r) => setTimeout(r, 60));
    obs.disconnect();
    return { mutations };
  })()`);

  if (mutationReport.mutations !== 0) {
    failures.push(`Layer 1 MutationObserver expected 0 mutations on equivalent frames, got ${mutationReport.mutations}`);
  }

  /* Layer 2: Quiescent state animation check */
  const animReport = await browser.evalJs(`(() => {
    const all = Array.from(document.querySelectorAll('*'));
    const activeAnimEls = [];
    for (const el of all) {
      const an = getComputedStyle(el).animationName;
      if (an && an !== 'none') {
        activeAnimEls.push({ tag: el.tagName, cls: el.className, animationName: an });
      }
    }
    const runningWebAnims = (document.getAnimations ? document.getAnimations() : []).filter((a) => a.playState === 'running').length;
    return { checkedCount: all.length, activeAnimEls, runningWebAnims };
  })()`);

  if (animReport.activeAnimEls.length !== 0 || animReport.runningWebAnims !== 0) {
    failures.push(`Layer 2 Quiescent animation violation: ${JSON.stringify(animReport)}`);
  }

  /* Layer 3: 3-second idle pixel diff across all 5 solid themes */
  const solidThemes = ['dark', 'light', 'midnight', 'warm-paper', 'high-contrast'];
  const idleDiffByTheme = {};
  for (const tm of solidThemes) {
    await browser.evalJs(`window.__FLX_TEST_API__.setThemeMode('${tm}')`);
    await sleep(220);
    const png0 = await browser.screenshotPng();
    await sleep(3000);
    const png1 = await browser.screenshotPng();
    const diff = diffPngBuffers(png0, png1);
    idleDiffByTheme[tm] = `${(diff.diffRatio * 100).toFixed(4)}%`;
    if (diff.diffPixels !== 0) {
      failures.push(`Layer 3 ${tm} 3s idle pixel diff non-zero: ${diff.diffPixels}/${diff.totalPixels} (${idleDiffByTheme[tm]})`);
    }
  }

  return {
    name: 'Gate 5: Three-Layer Zero-Flicker Gate',
    passed: failures.length === 0,
    equivalentFrameMutations: mutationReport.mutations,
    quiescentActiveAnimations: animReport.activeAnimEls.length + animReport.runningWebAnims,
    idleDiffByTheme,
    failures
  };
}

/* ==========================================================================
   Gate 6 — Real Headless Screenshot Evidence (design/evidence/, < 1.5 MB)
   ========================================================================== */

async function runGate6Screenshots(browser, baseUrl) {
  fs.mkdirSync(EVIDENCE_DIR, { recursive: true });
  for (const old of fs.readdirSync(EVIDENCE_DIR)) {
    if (old.endsWith('.png')) {
      fs.unlinkSync(path.join(EVIDENCE_DIR, old));
    }
  }

  const shots = [
    {
      file: '01-desktop-light.png',
      width: 1440,
      height: 900,
      url: '/prototype/index.html?stage=pure&ff=desktop&lang=zh-Hans&theme=light&inspector=0'
    },
    {
      file: '02-desktop-dark-inspector-ai-lease.png',
      width: 1440,
      height: 900,
      url: '/prototype/index.html?stage=pure&ff=desktop&lang=zh-Hans&theme=dark&inspector=1&tab=leases'
    },
    {
      file: '03-desktop-dark-route-diagnostics.png',
      width: 1440,
      height: 900,
      url: '/prototype/index.html?stage=pure&ff=desktop&lang=en&theme=dark&inspector=1&tab=route'
    },
    {
      file: '04-desktop-light-empty-lease.png',
      width: 1440,
      height: 900,
      url: '/prototype/index.html?stage=pure&ff=desktop&lang=zh-Hans&theme=light&inspector=0&leases=0'
    },
    {
      file: '05-mobile-dark.png',
      width: 390,
      height: 844,
      url: '/prototype/index.html?stage=pure&ff=mobile&lang=zh-Hans&theme=dark'
    },
    {
      file: '06-tv-10foot-focus.png',
      width: 1920,
      height: 1080,
      url: '/prototype/index.html?stage=pure&ff=tv&lang=zh-Hans&theme=dark',
      afterLoad: async () => {
        await browser.evalJs(`window.__FLX_TEST_API__.focusTvIndex(4)`);
        await sleep(160);
      }
    },
    {
      file: '07-router-compact-800.png',
      width: 800,
      height: 640,
      url: '/prototype/index.html?stage=pure&ff=router-compact&lang=de&theme=dark'
    },
    {
      file: '08-extension-360.png',
      width: 360,
      height: 520,
      url: '/prototype/index.html?stage=pure&ff=extension&lang=zh-Hans&theme=dark'
    },
    {
      file: '09-desktop-ar-rtl-lang-popover.png',
      width: 1440,
      height: 900,
      url: '/prototype/index.html?stage=pure&ff=desktop&lang=ar&theme=dark&inspector=1&tab=leases',
      afterLoad: async () => {
        await browser.evalJs(`window.__FLX_TEST_API__.openLanguagePopover()`);
        await sleep(160);
      }
    },
    {
      file: '10-desktop-midnight.png',
      width: 1440,
      height: 900,
      url: '/prototype/index.html?stage=pure&ff=desktop&lang=zh-Hans&theme=midnight&inspector=1&tab=nodes'
    },
    {
      file: '11-desktop-warm-paper.png',
      width: 1440,
      height: 900,
      url: '/prototype/index.html?stage=pure&ff=desktop&lang=en&theme=warm-paper&inspector=0',
      afterLoad: async () => {
        await browser.evalJs(`window.__FLX_TEST_API__.openThemePopover()`);
        await sleep(160);
      }
    },
    {
      file: '12-desktop-high-contrast.png',
      width: 1440,
      height: 900,
      url: '/prototype/index.html?stage=pure&ff=desktop&lang=zh-Hans&theme=high-contrast&inspector=1&tab=route'
    }
  ];

  const manifest = [];
  let totalBytes = 0;

  for (const shot of shots) {
    await browser.setViewport(shot.width, shot.height, 1);
    await browser.navigate(`${baseUrl}${shot.url}`);
    if (shot.afterLoad) await shot.afterLoad();
    const png = await browser.screenshotPng();
    const outPath = path.join(EVIDENCE_DIR, shot.file);
    fs.writeFileSync(outPath, png);
    totalBytes += png.length;
    manifest.push({
      file: path.relative(REPO_ROOT, outPath),
      viewport: `${shot.width}x${shot.height}`,
      bytes: png.length
    });
  }

  const maxBytes = 1.5 * 1024 * 1024;
  return {
    name: 'Gate 6: Real Headless Screenshot Evidence',
    passed: manifest.length === shots.length && totalBytes < maxBytes,
    totalBytes,
    totalKB: Number((totalBytes / 1024).toFixed(1)),
    limitKB: 1536,
    screenshots: manifest
  };
}

/* ==========================================================================
   Gate 7 — WCAG Mathematical Contrast Gate (Direct tokens.json Verification)
   ========================================================================== */

function parseHexColor(hex) {
  const clean = String(hex || '').trim().replace(/^#/, '');
  if (!/^[0-9a-fA-F]{6}$/.test(clean)) {
    throw new Error(`Invalid 6-digit hex color token: ${hex}`);
  }
  return [
    parseInt(clean.slice(0, 2), 16),
    parseInt(clean.slice(2, 4), 16),
    parseInt(clean.slice(4, 6), 16)
  ];
}

function relativeLuminance(hex) {
  const [r, g, b] = parseHexColor(hex).map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrastRatio(hexA, hexB) {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return (lighter + 0.05) / (darker + 0.05);
}

function runGate7WcagContrast() {
  const tokensPath = path.join(DESIGN_DIR, 'tokens', 'tokens.json');
  const cssPath = path.join(DESIGN_DIR, 'tokens', 'tokens.css');
  const tokens = JSON.parse(fs.readFileSync(tokensPath, 'utf8'));
  const cssSrc = fs.readFileSync(cssPath, 'utf8');

  const expectedModes = ['system', 'light', 'dark', 'midnight', 'warm-paper', 'high-contrast'];
  const solidThemes = ['light', 'dark', 'midnight', 'warm-paper', 'high-contrast'];
  const failures = [];
  const matrix = {};

  if (!tokens.meta || JSON.stringify(tokens.meta.themeModes) !== JSON.stringify(expectedModes)) {
    failures.push(`tokens.json meta.themeModes mismatch: ${JSON.stringify(tokens.meta ? tokens.meta.themeModes : null)}`);
  }

  for (const themeId of solidThemes) {
    if (themeId !== 'light' && !cssSrc.includes(`[data-theme="${themeId}"]`)) {
      failures.push(`tokens.css missing [data-theme="${themeId}"] block`);
    }
    const palette = tokens.shared && tokens.shared.color && tokens.shared.color[themeId];
    if (!palette) {
      failures.push(`tokens.json missing shared.color.${themeId}`);
      continue;
    }

    const isHc = themeId === 'high-contrast';
    const minPrimary = isHc ? 12.0 : 7.0;
    const minSecondary = isHc ? 7.0 : 4.5;
    const minMuted = isHc ? 7.0 : 4.5;
    const minButton = 4.5;

    const ratios = {
      primaryOnCanvas: Number(contrastRatio(palette.textPrimary, palette.bgCanvas).toFixed(2)),
      primaryOnSidebar: Number(contrastRatio(palette.textPrimary, palette.bgSidebar).toFixed(2)),
      secondaryOnCanvas: Number(contrastRatio(palette.textSecondary, palette.bgCanvas).toFixed(2)),
      secondaryOnSidebar: Number(contrastRatio(palette.textSecondary, palette.bgSidebar).toFixed(2)),
      mutedOnCanvas: Number(contrastRatio(palette.textMuted, palette.bgCanvas).toFixed(2)),
      mutedOnSidebar: Number(contrastRatio(palette.textMuted, palette.bgSidebar).toFixed(2)),
      mutedOnElevated: Number(contrastRatio(palette.textMuted, palette.bgElevated).toFixed(2)),
      buttonContrastOnAccent: Number(contrastRatio(palette.accentContrast, palette.accent).toFixed(2))
    };
    matrix[themeId] = ratios;

    if (ratios.primaryOnCanvas < minPrimary) {
      failures.push(`${themeId}: textPrimary on bgCanvas = ${ratios.primaryOnCanvas} < ${minPrimary}`);
    }
    if (ratios.primaryOnSidebar < minPrimary) {
      failures.push(`${themeId}: textPrimary on bgSidebar = ${ratios.primaryOnSidebar} < ${minPrimary}`);
    }
    if (ratios.secondaryOnCanvas < minSecondary) {
      failures.push(`${themeId}: textSecondary on bgCanvas = ${ratios.secondaryOnCanvas} < ${minSecondary}`);
    }
    if (ratios.secondaryOnSidebar < minSecondary) {
      failures.push(`${themeId}: textSecondary on bgSidebar = ${ratios.secondaryOnSidebar} < ${minSecondary}`);
    }
    if (ratios.mutedOnCanvas < minMuted) {
      failures.push(`${themeId}: textMuted on bgCanvas = ${ratios.mutedOnCanvas} < ${minMuted}`);
    }
    if (ratios.mutedOnSidebar < minMuted) {
      failures.push(`${themeId}: textMuted on bgSidebar = ${ratios.mutedOnSidebar} < ${minMuted}`);
    }
    if (ratios.mutedOnElevated < minMuted) {
      failures.push(`${themeId}: textMuted on bgElevated = ${ratios.mutedOnElevated} < ${minMuted}`);
    }
    if (ratios.buttonContrastOnAccent < minButton) {
      failures.push(`${themeId}: accentContrast on accent = ${ratios.buttonContrastOnAccent} < ${minButton}`);
    }
  }

  return {
    name: 'Gate 7: WCAG Mathematical Contrast Gate (All 5 Solid Themes)',
    passed: failures.length === 0,
    themesChecked: solidThemes.length,
    matrix,
    failures
  };
}

/* ==========================================================================
   Main Entry
   ========================================================================== */

async function main() {
  const results = [];

  results.push(runGate1ZeroEmoji());
  results.push(runGate2SyntaxAndCss());

  const { server, baseUrl } = await startStaticServer(DESIGN_DIR);
  const browser = await launchChrome();

  try {
    results.push(await runGate3LayoutAndTheme(browser, baseUrl));
    results.push(await runGate4I18nProbe(browser, baseUrl));
    results.push(await runGate5ZeroFlicker(browser, baseUrl));
    results.push(await runGate6Screenshots(browser, baseUrl));
  } finally {
    await browser.close();
    server.close();
  }

  results.push(runGate7WcagContrast());

  const allPassed = results.every((r) => r.passed);
  const summary = {
    timestamp: new Date().toISOString(),
    allPassed,
    gates: results
  };

  fs.mkdirSync(EVIDENCE_DIR, { recursive: true });
  fs.writeFileSync(path.join(EVIDENCE_DIR, 'gate-report.json'), JSON.stringify(summary, null, 2) + '\n');

  console.log('\n=== flx UI Design System 7-Gate Verification Report ===');
  for (const g of results) {
    console.log(`[${g.passed ? 'PASS' : 'FAIL'}] ${g.name}`);
    if (!g.passed) {
      console.log('  Details:', JSON.stringify(g, null, 2));
    }
  }
  const g6 = results[5];
  const g7 = results[6];
  console.log(`\nScreenshots: ${g6.screenshots.length} files, total ${g6.totalKB} KB (limit ${g6.limitKB} KB)`);
  console.log('WCAG Contrast Matrix:', JSON.stringify(g7.matrix, null, 2));
  console.log(`Report saved: design/evidence/gate-report.json\n`);

  if (!allPassed) {
    process.exit(1);
  }
}

main().catch((err) => {
  console.error('Verification suite crashed:', err);
  process.exit(1);
});
