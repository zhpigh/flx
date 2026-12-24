#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
/**
 * Wave 18B unified 6-platform static, contract-alignment, and real compiler/test gate:
 *   - clients/windows
 *   - clients/linux
 *   - clients/ios       (real `swift test` + real iOS Simulator SDK `swift build`)
 *   - clients/harmonyos
 *   - clients/tv        (real `swift test` + real tvOS Simulator SDK `swift build`)
 *   - clients/watch     (real `swift test` + real watchOS Simulator SDK `swift build`)
 *
 * Also invokes `packaging/scripts/verify-platform-shells.py --check --selftest`
 * and cleans temporary `.build/` directories on completion.
 */

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '../..');
const CONTRACT_PATH = path.join(REPO_ROOT, 'contracts/rpc-contract-vectors.json');

const MAX_LINES = 400;
const PLATFORMS = [
  'clients/windows',
  'clients/linux',
  'clients/ios',
  'clients/harmonyos',
  'clients/tv',
  'clients/watch'
];

const REQUIRED_FILES = [
  // Windows
  'clients/windows/FlxService/FlxCoreNative.cs',
  'clients/windows/FlxService/FlxWindowsService.cs',
  'clients/windows/FlxShell/FlxThemeTokens.cs',
  'clients/windows/FlxShell/FlxWave18Models.cs',
  'clients/windows/FlxShell/FlxRpcClient.cs',
  'clients/windows/FlxShell/FlxWindowsViews.cs',
  'clients/windows/FlxShell/MainWindow.xaml.cs',
  'clients/windows/FlxShell/FlxWindows.csproj',
  'clients/windows/Scripts/allow-windows-defender.ps1',
  'clients/windows/Scripts/verify-windows.sh',
  // Linux / FreeBSD
  'clients/linux/systemd/flx-daemon.service',
  'clients/linux/nftables/flx-tproxy.nft',
  'clients/linux/gtk4/flx_wave18_models.py',
  'clients/linux/gtk4/flx_rpc_client.py',
  'clients/linux/gtk4/flx_panel.py',
  'clients/linux/scripts/install-linux.sh',
  'clients/linux/scripts/firewall-allow.sh',
  'clients/linux/scripts/verify-linux.sh',
  'clients/linux/freebsd/flx_daemon.rc',
  // iOS
  'clients/ios/Package.swift',
  'clients/ios/Sources/FlxIosModels/FlxWave18Models.swift',
  'clients/ios/Sources/FlxIosModels/FlxWave18MeshModels.swift',
  'clients/ios/Sources/FlxIosModels/FlxIosRpcClient.swift',
  'clients/ios/Sources/FlxIosCore/FlxCoreFfiBridge.swift',
  'clients/ios/Sources/FlxIosCore/FlxThemeTokens.swift',
  'clients/ios/Sources/FlxIosPacketTunnel/PacketTunnelProvider.swift',
  'clients/ios/Sources/FlxIosApp/FlxIosHomeView.swift',
  'clients/ios/Sources/FlxIosApp/FlxIosNodesView.swift',
  'clients/ios/Sources/FlxIosApp/FlxIosRulesView.swift',
  'clients/ios/Sources/FlxIosApp/FlxIosMeshView.swift',
  'clients/ios/Sources/FlxIosApp/Intents/FlxIntents.swift',
  'clients/ios/Tests/FlxIosTests/FlxIosWave18Tests.swift',
  // HarmonyOS NEXT
  'clients/harmonyos/entry/src/main/cpp/flx_ohos_napi.c',
  'clients/harmonyos/entry/src/main/ets/ffi/FlxNativeNapi.d.ts',
  'clients/harmonyos/entry/src/main/ets/theme/FlxThemeTokens.ets',
  'clients/harmonyos/entry/src/main/ets/model/FlxWave18Models.ets',
  'clients/harmonyos/entry/src/main/ets/rpc/FlxHarmonyRpcClient.ets',
  'clients/harmonyos/entry/src/main/ets/i18n/FlxHarmonyI18n.ets',
  'clients/harmonyos/entry/src/main/ets/pages/FlxMainPage.ets',
  'clients/harmonyos/entry/src/main/ets/pages/FlxNodesPanel.ets',
  'clients/harmonyos/entry/src/main/ets/pages/FlxRulesPanel.ets',
  'clients/harmonyos/entry/src/main/ets/pages/FlxMeshPanel.ets',
  'clients/harmonyos/entry/src/main/ets/vpn/FlxVpnExtensionAbility.ets',
  // TV (tvOS + Android TV)
  'clients/tv/Package.swift',
  'clients/tv/models/FlxTvWave18Models.swift',
  'clients/tv/tvos/FlxTvHomeView.swift',
  'clients/tv/tvos/FlxTvPacketTunnelProvider.swift',
  'clients/tv/lan-push/BonjourLanPushProtocol.swift',
  'clients/tv/Tests/FlxTvTests/FlxTvWave18Tests.swift',
  'clients/tv/android-tv/AndroidManifest.xml',
  'clients/tv/android-tv/FlxAndroidTvModels.kt',
  'clients/tv/android-tv/FlxAndroidTvHomeScreen.kt',
  // Watch (watchOS + Wear OS + HarmonyOS Watch)
  'clients/watch/Package.swift',
  'clients/watch/SPEC.md',
  'clients/watch/Sources/FlxWatchCore/FlxWatchModels.swift',
  'clients/watch/Sources/FlxWatchApp/FlxWatchHomeView.swift',
  'clients/watch/Sources/FlxWatchApp/FlxWatchComplication.swift',
  'clients/watch/Tests/FlxWatchTests/FlxWatchWave18Tests.swift',
  'clients/watch/wearos/FlxWearOsCompanion.kt',
  'clients/watch/harmony-watch/FlxHarmonyWatchPage.ets'
];

// Built dynamically so forbidden names are checked without repeating product slogans
const COMPETITOR_RE = new RegExp(
  '\\b(' + [
    'mihomo', 'sing-box', 'singbox', 'clash', 'shadowrocket',
    'quantumult', 'v2rayn', 'v2rayng', 'nekoray', 'nekobox', 'kitsunebi', 'hiddify'
  ].join('|') + ')\\b',
  'i'
);

const SECRET_OR_PATH_PATTERNS = [
  /\/Users\/[A-Za-z0-9._-]+\//,
  /C:\\Users\\[A-Za-z0-9._-]+\\/,
  /-----BEGIN [A-Z ]*PRIVATE KEY-----/,
  /\bsk-[A-Za-z0-9]{20,}\b/,
  /\bghp_[A-Za-z0-9]{20,}\b/
];

const COPYLEFT_RE = /(SPDX-License-Identifier|license)\s*[:=]\s*['"]?[^\n]*\b(A?GPL|LGPL|SSPL)\b/i;

function isEmojiCodePoint(cp) {
  return (cp >= 0x1F300 && cp <= 0x1FAFF)
    || (cp >= 0x2600 && cp <= 0x27BF)
    || (cp >= 0x1F1E6 && cp <= 0x1F1FF);
}

function walkPlatformFiles(relRoot) {
  const absRoot = path.join(REPO_ROOT, relRoot);
  const files = [];
  if (!fs.existsSync(absRoot)) return files;
  const stack = [absRoot];
  while (stack.length > 0) {
    const dir = stack.pop();
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (entry.name === '.build' || entry.name === '.git' || entry.name === '__pycache__' || entry.name === '.swiftpm') {
        continue;
      }
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) stack.push(full);
      else if (entry.isFile()) files.push(full);
    }
  }
  return files.sort();
}

function readConcatPlatform(relRoot) {
  return walkPlatformFiles(relRoot)
    .map((f) => fs.readFileSync(f, 'utf8'))
    .join('\n');
}

function runCommand(cmd, args, cwd = REPO_ROOT) {
  execFileSync(cmd, args, { cwd, stdio: 'inherit' });
}

function cleanupBuildDirs() {
  for (const rel of ['clients/ios/.build', 'clients/tv/.build', 'clients/watch/.build', 'clients/linux/gtk4/__pycache__']) {
    const full = path.join(REPO_ROOT, rel);
    if (fs.existsSync(full)) {
      fs.rmSync(full, { recursive: true, force: true });
    }
  }
}

async function verifyHarmonyOsRuntimeVectors() {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'flx-ohos-w38-'));
  try {
    const srcDir = path.join(REPO_ROOT, 'clients/harmonyos/entry/src/main/ets/model');
    const files = [
      'FlxWave18Models.ets',
      'FlxFeedbackSanitizerCore.ets',
      'FlxFeedbackSanitizerKv.ets',
      'FlxFeedbackSanitizerTokens.ets',
      'FlxWave3031Models.ets'
    ];
    for (const f of files) {
      let code = fs.readFileSync(path.join(srcDir, f), 'utf8');
      code = code.replace(/(from\s+['"]\.\/[A-Za-z0-9_]+)(['"])/g, '$1.ts$2');
      fs.writeFileSync(path.join(tmpDir, f.replace(/\.ets$/, '.ts')), code, 'utf8');
    }
    const mod = await import(pathToFileURL(path.join(tmpDir, 'FlxWave3031Models.ts')).href);
    const vecs = JSON.parse(fs.readFileSync(path.join(REPO_ROOT, 'contracts/feedback-contract-vectors.json'), 'utf8'));

    for (const v of vecs.redaction_vectors) {
      const sr = mod.sanitizeFeedbackText(v.raw_input, v.known_terms, v.max_chars);
      assert.equal(sr.text, v.expected_sanitized, `HarmonyOS vector ${v.name} mismatch`);
      assert.equal(sr.report.verified, true, `HarmonyOS vector ${v.name} must verify clean`);
      assert.ok(sr.report.totalRedactions >= v.expected_min_redactions, `HarmonyOS vector ${v.name} redaction count`);
      const pv = mod.buildFeedbackPreview('bug', v.raw_input, 'zh-Hans', v.known_terms);
      assert.ok(pv && pv.redaction.verified, `HarmonyOS preview ${v.name} verifyClean failed`);
      for (const bad of v.forbidden_substrings) {
        assert.ok(!pv.jsonPlaintext.includes(bad) && !pv.markdownBundle.includes(bad), `HarmonyOS ${v.name} leaked ${bad}`);
      }
    }

    for (const v of vecs.utf8_cjk_vectors) {
      if (v.summary) {
        const pv = mod.buildFeedbackPreview('bug', v.summary, 'zh-Hans', v.known_terms);
        assert.ok(pv && pv.redaction.verified, `HarmonyOS CJK ${v.name} failed`);
        assert.equal(pv.relayBytes, Buffer.byteLength(pv.jsonPlaintext, 'utf8'), 'HarmonyOS P1-5 relayBytes must count real UTF-8 bytes');
        for (const req of v.expected_contains) assert.ok(pv.sanitizedSummary.includes(req), `HarmonyOS ${v.name} missing ${req}`);
        for (const bad of v.forbidden_substrings) assert.ok(!pv.jsonPlaintext.includes(bad), `HarmonyOS ${v.name} leaked ${bad}`);
      } else if (v.repeat_phrase) {
        const pv = mod.buildFeedbackPreview('bug', v.repeat_phrase.repeat(v.repeat_count), 'zh-Hans', v.known_terms);
        assert.ok(pv && pv.redaction.verified, `HarmonyOS CJK overlong ${v.name} failed`);
        assert.equal(pv.relayBytes, Buffer.byteLength(pv.jsonPlaintext, 'utf8'), 'HarmonyOS overlong CJK UTF-8 byte count mismatch');
        assert.ok(Array.from(pv.sanitizedSummary).length <= v.expected_max_summary_chars);
        assert.ok(pv.githubIssueUrl.length <= v.expected_github_url_max_len && !pv.githubIssueUrl.endsWith('%'));
        assert.ok(pv.mailtoUrl.length <= v.expected_mailto_url_max_len && !pv.mailtoUrl.endsWith('%'));
      }
    }

    // Wave 35 extended secrets + fail-closed verifyClean + P2-1/P2-2/P2-3 checks
    const extra = 'wireguard://k@1.2.3.4:51820 https%3A%2F%2Fsub.evil.example%2Fsub%3Ftoken%3Ds9 '
      + 'AKIAIOSFODNN7EXAMPLE xoxb-1234567890-abcdef github_pat_1234567890abcdef '
      + 'eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1c2VyIn0.sig_secret_99 Basic dXNlcjpwYXNz '
      + '+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA '
      + '2001:db8::42 /users/MixedUser/cfg -----begin rsa key-----\nUNCLOSED';
    const exPv = mod.buildFeedbackPreview('bug', extra, 'en', []);
    assert.ok(exPv && exPv.redaction.verified, 'HarmonyOS Wave 35 extended preview must verify clean');
    for (const bad of ['wireguard://', 'sub.evil.example', 'AKIAIOSFODNN7EXAMPLE', 'xoxb-1234567890', 'github_pat_1234567890', 'sig_secret_99', 'dXNlcjpwYXNz', '+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=', 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA', '2001:db8::42', 'MixedUser', 'UNCLOSED']) {
      assert.ok(!exPv.jsonPlaintext.includes(bad), `HarmonyOS leaked ${bad}`);
    }
    for (const unclean of [
      '{"summary":"https://evil.example/x"}',
      '{"summary":"https%3A%2F%2Fevil.example%2Fx"}',
      '{"summary":"-----BEGIN ' + 'OPENSSH PRIVATE KEY-----"}',
      '{"summary":"password=secret123"}',
      '{"summary":"203.0.113.9"}',
      '{"summary":"+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}'
    ]) {
      assert.notEqual(mod.verifyClean(unclean), null, `HarmonyOS verifyClean failed open on ${unclean}`);
    }
    // P2-3: same-length summaries MUST produce distinct FNV-64 feedback IDs
    const pvA = mod.buildFeedbackPreview('bug', 'Alpha issue one', 'en', []);
    const pvB = mod.buildFeedbackPreview('bug', 'Bravo issue two', 'en', []);
    assert.notEqual(pvA.id, pvB.id, 'HarmonyOS P2-3 feedback ID must hash content, not length');
    // P2-2: reserved slugs rejected
    assert.notEqual(mod.makeSafeSlug('localhost', 'circle', new Set()), 'localhost');
    assert.notEqual(mod.makeSafeSlug('direct', 'grp', new Set()), 'direct');
    // P2-1: VPN share requires existing group & group delete clears bound circles
    assert.equal(mod.resolveVpnShareTargetGroup([], 'missing'), null);
    const c1 = Object.assign(mod.createIsolatedCircle('family', 'Family', 2), { vpnShareMode: 'exit_only', vpnShareTargetGroupId: 'ai-line' });
    const cleared = mod.clearCirclesForDeletedGroup([c1], 'ai-line');
    assert.equal(cleared[0].vpnShareMode, 'disabled');
    assert.equal(cleared[0].vpnShareTargetGroupId, '');
    console.log('PASS HarmonyOS runtime contract vector verification (redaction_vectors + utf8_cjk_vectors + Wave 35/38)');
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

async function main() {
  const errors = [];
  const contract = JSON.parse(fs.readFileSync(CONTRACT_PATH, 'utf8'));

  // 1. Required files exist
  for (const rel of REQUIRED_FILES) {
    if (!fs.existsSync(path.join(REPO_ROOT, rel))) {
      errors.push(`[Missing] ${rel}`);
    }
  }

  // 2. Per-file static gates across all 6 platform roots
  let totalFiles = 0;
  for (const root of PLATFORMS) {
    const files = walkPlatformFiles(root);
    totalFiles += files.length;
    for (const file of files) {
      const rel = path.relative(REPO_ROOT, file);
      const text = fs.readFileSync(file, 'utf8');
      const lines = text.split(/\r?\n/);

      if (lines.length > MAX_LINES) {
        errors.push(`[LineCap] ${rel}: ${lines.length} lines (max ${MAX_LINES})`);
      }
      if (COPYLEFT_RE.test(text)) {
        errors.push(`[License] Disallowed copyleft declaration in ${rel}`);
      }
      if (COMPETITOR_RE.test(text)) {
        const m = text.match(COMPETITOR_RE);
        errors.push(`[Competitor] Forbidden name '${m[0]}' in ${rel}`);
      }
      for (const re of SECRET_OR_PATH_PATTERNS) {
        if (re.test(text)) {
          errors.push(`[Hygiene] Secret or personal path matched ${re} in ${rel}`);
        }
      }
      for (let i = 0; i < lines.length; i += 1) {
        for (const ch of lines[i]) {
          const cp = ch.codePointAt(0);
          if (cp !== undefined && isEmojiCodePoint(cp)) {
            errors.push(`[Emoji] ${rel}:${i + 1} contains U+${cp.toString(16).toUpperCase()}`);
            break;
          }
        }
      }
      // Forbid old 3-mode foreground UI arrays like ['rule', 'global', 'direct']
      if (/\[\s*['"]rule['"]\s*,\s*['"]global['"]\s*,\s*['"]direct['"]\s*\]/.test(text)) {
        errors.push(`[TwoMode] Forbidden 3-mode foreground array in ${rel}`);
      }
      // Forbid bare trash icon identifiers in UI views
      if (/systemImage\s*:\s*["']trash|Image\(systemName:\s*["']trash/.test(text)) {
        errors.push(`[NoBareTrash] Forbidden bare trash icon in ${rel}`);
      }
    }
  }

  // 3. Wave 18B Product Constitution & Contract Vector Alignment across all 6 platforms
  const fullDesktopMobile = ['clients/windows', 'clients/linux', 'clients/ios', 'clients/harmonyos'];
  const matchedLayers = contract.enums.MatchedLayer.canonical_wire;
  const conditionTypes = contract.enums.UserRuleConditionType.canonical_wire;
  const nodePolicyModes = contract.enums.NodePolicyMode.canonical_wire;

  for (const root of fullDesktopMobile) {
    const blob = readConcatPlatform(root);
    for (const token of [
      'auto:fastest',
      'rules.list',
      'rules.set',
      'rules.test',
      'allow_only',
      'direct_bypass',
      'pair.create',
      'pair.regenerate',
      'mesh.disconnect',
      'mesh.reconnect',
      'mesh.forget',
      'sub.share.decide',
      'nodes_only',
      'heal.run',
      'circle.list',
      'circle.create',
      'circle.toggle',
      'circle.set_vpn_share',
      'circle.add_bridge',
      'src_circle',
      'src_peer',
      'dst_circle',
      'dst_peer',
      'dst_port',
      'group.list',
      'group.upsert',
      'group.toggle',
      'group.delete',
      'group.select_pool',
      'route.active_exits',
      'strict_hold',
      'exit_only',
      'hard_isolated',
      'feedback.preview',
      'feedback.submit',
      'feedback.crash_pending',
      'feedback.crash_dismiss',
      'sovereign.feedback.v1',
      'user_consented',
      'anonymous-relay',
      'github-url',
      'mailto',
      ...matchedLayers,
      ...conditionTypes,
      ...nodePolicyModes
    ]) {
      if (!blob.includes(token)) {
        errors.push(`[ContractParity] ${root} missing required Wave 18B contract token: ${token}`);
      }
    }
    const nonTestBlob = walkPlatformFiles(root)
      .filter((f) => {
        const rel = path.relative(REPO_ROOT, f);
        return !rel.includes('/Tests/') && !rel.includes('/scripts/') && !rel.includes('/Scripts/');
      })
      .map((f) => fs.readFileSync(f, 'utf8'))
      .join('\n');
    for (const stale of ['source_circle_id', 'target_circle_id', 'allowed_ports']) {
      if (nonTestBlob.includes(stale)) {
        errors.push(`[AddBridgeDrift] ${root} still contains stale key: ${stale}`);
      }
    }
  }

  // TV & Watch required Wave 18B tokens
  for (const [root, required] of [
    ['clients/tv', ['auto:fastest', 'pair.regenerate', 'nodes_only', 'anti_self_lockout', 'node_policy', 'user_rule', 'global_default', 'api_endpoint', 'process_and_target']],
    ['clients/watch', ['auto:fastest', 'mode.set', 'node.select', 'pair.approve', 'pair.regenerate', 'sub.share.decide', 'nodes_only', 'anti_self_lockout', 'api_endpoint', 'process_and_target']]
  ]) {
    const blob = readConcatPlatform(root);
    for (const token of required) {
      if (!blob.includes(token)) {
        errors.push(`[ContractParity] ${root} missing required Wave 18B token: ${token}`);
      }
    }
  }

  if (errors.length > 0) {
    for (const err of errors) console.error(`FAIL: ${err}`);
    process.exit(1);
  }
  console.log(`PASS static & contract checks (${totalFiles} files across 6 platforms, 0 emoji, 0 competitors, 0 leaks, <=400 lines)`);

  // 4. Real toolchains & shell verification
  cleanupBuildDirs();
  try {
    console.log('--- Running Windows static verification ---');
    runCommand('bash', ['clients/windows/Scripts/verify-windows.sh']);

    console.log('--- Running Linux/FreeBSD verification ---');
    runCommand('bash', ['clients/linux/scripts/verify-linux.sh']);

    console.log('--- Running HarmonyOS runtime feedback-contract-vectors verification ---');
    await verifyHarmonyOsRuntimeVectors();

    console.log('--- Running packaging/scripts/verify-platform-shells.py --check --selftest ---');
    runCommand('python3', ['packaging/scripts/verify-platform-shells.py', '--check', '--selftest']);

    console.log('--- Running clients/ios swift test + iOS Simulator swift build ---');
    runCommand('swift', ['test'], path.join(REPO_ROOT, 'clients/ios'));
    const iosSdk = execFileSync('xcrun', ['--sdk', 'iphonesimulator', '--show-sdk-path'], { encoding: 'utf8' }).trim();
    runCommand('swift', ['build', '--triple', 'arm64-apple-ios17.0-simulator', '--sdk', iosSdk], path.join(REPO_ROOT, 'clients/ios'));

    console.log('--- Running clients/tv swift test + tvOS Simulator swift build ---');
    runCommand('swift', ['test'], path.join(REPO_ROOT, 'clients/tv'));
    const tvosSdk = execFileSync('xcrun', ['--sdk', 'appletvsimulator', '--show-sdk-path'], { encoding: 'utf8' }).trim();
    runCommand('swift', ['build', '--triple', 'arm64-apple-tvos17.0-simulator', '--sdk', tvosSdk], path.join(REPO_ROOT, 'clients/tv'));

    console.log('--- Running clients/watch swift test + watchOS Simulator swift build ---');
    runCommand('swift', ['test'], path.join(REPO_ROOT, 'clients/watch'));
    const watchosSdk = execFileSync('xcrun', ['--sdk', 'watchsimulator', '--show-sdk-path'], { encoding: 'utf8' }).trim();
    runCommand('swift', ['build', '--triple', 'arm64-apple-watchos10.0-simulator', '--sdk', watchosSdk], path.join(REPO_ROOT, 'clients/watch'));
  } finally {
    cleanupBuildDirs();
  }

  console.log('PASS ALL WAVE 18B 6-PLATFORM GATES (Windows / Linux / iOS / HarmonyOS / TV / Watch)');
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
