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
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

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

function main() {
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

main();
