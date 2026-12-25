// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyRpcClient } from './FlxHarmonyRpcClient';
import {
  FlxMeshSelfDeviceConfig,
  FlxOpenAccessConfig,
  FlxRemoteRuleSet,
  FlxSubFetchVia,
  FlxSubUserAgent
} from '../model/FlxV1Models';

/**
 * HarmonyOS NEXT V1 JSON-RPC 2.0 helper wrapping `FlxHarmonyRpcClient`:
 * `ruleset.*`, `rules.geosite_update`, `sub.{fetch,refresh}` (`fetch_via` + `user_agent`),
 * `mesh.{device_update,subnet_*,relay_*}`, `backup.{export,import}`, `config.reset`,
 * and `open_access.{status,set}`.
 */
export class FlxHarmonyRpcV1 {
  private readonly rpc: FlxHarmonyRpcClient;

  constructor(rpc: FlxHarmonyRpcClient) {
    this.rpc = rpc;
  }

  private human(extra: Record<string, Object>): Record<string, Object> {
    const out: Record<string, Object> = {
      actor_kind: 'human',
      actor_id: 'harmonyos-arkui',
      trust: 'trusted_user'
    };
    const keys = Object.keys(extra);
    for (let i = 0; i < keys.length; i++) {
      out[keys[i]] = extra[keys[i]];
    }
    return out;
  }

  rulesetList(locale?: string): string {
    return this.rpc.call('ruleset.list', this.human({}), locale);
  }

  rulesetUpsert(rs: FlxRemoteRuleSet, locale?: string): string {
    return this.rpc.call('ruleset.upsert', this.human({
      id: rs.id,
      name: rs.name,
      url: rs.url,
      format: rs.format
    }), locale);
  }

  rulesetRemove(id: string, locale?: string): string {
    return this.rpc.call('ruleset.remove', this.human({ id: id }), locale);
  }

  rulesetRefresh(id?: string, locale?: string): string {
    const extra: Record<string, Object> = id ? { id: id } : {};
    return this.rpc.call('ruleset.refresh', this.human(extra), locale);
  }

  geositeUpdate(sourceUrl: string, locale?: string): string {
    return this.rpc.call('rules.geosite_update', this.human({ url: sourceUrl }), locale);
  }

  subFetch(url: string, name: string, fetchVia: FlxSubFetchVia, userAgent: FlxSubUserAgent, locale?: string): string {
    return this.rpc.call('sub.fetch', this.human({
      url: url,
      group: name,
      fetch_via: fetchVia,
      user_agent: userAgent
    }), locale);
  }

  subRefresh(subId: string, fetchVia: FlxSubFetchVia, userAgent: FlxSubUserAgent, locale?: string): string {
    return this.rpc.call('sub.refresh', this.human({
      group: subId,
      fetch_via: fetchVia,
      user_agent: userAgent
    }), locale);
  }

  meshDeviceUpdate(cfg: FlxMeshSelfDeviceConfig, locale?: string): string {
    return this.rpc.call('mesh.device_update', this.human({
      id: 'self',
      name: cfg.deviceName,
      shields_up: cfg.shieldsUp,
      allow_exit_node: cfg.allowExitNode,
      share_local_subnet: cfg.subnetSharingEnabled,
      subnet_cidrs: cfg.subnetSharingEnabled ? cfg.subnetRoutes : [],
      circles: cfg.circleIds,
      lan_ips: cfg.lanIps
    }), locale);
  }

  meshSubnetSet(routes: string[], enabled: boolean, locale?: string): string {
    return this.rpc.call('mesh.subnet_set', this.human({ cidrs: routes, share_local_subnet: enabled }), locale);
  }

  meshSubnetList(locale?: string): string {
    return this.rpc.call('mesh.subnet_list', this.human({}), locale);
  }

  meshRelayList(locale?: string): string {
    return this.rpc.call('mesh.relay_list', this.human({}), locale);
  }

  meshRelaySet(relayUrl: string, locale?: string): string {
    const trimmed = relayUrl.trim();
    const extra: Record<string, Object> = trimmed.length > 0 ? { url: trimmed } : { clear: true };
    return this.rpc.call('mesh.relay_set', this.human(extra), locale);
  }

  meshNearbyDiscover(timeoutMs: number = 400, locale?: string): string {
    return this.rpc.call('mesh.nearby_discover', this.human({ timeout_ms: timeoutMs }), locale);
  }

  meshSasCode(peerPubkeyHex: string, locale?: string): string {
    return this.rpc.call('mesh.sas_code', this.human({ peer_pubkey_hex: peerPubkeyHex }), locale);
  }

  backupExport(passphrase: string, outputPath: string, locale?: string): string {
    return this.rpc.call('backup.export', this.human({
      passphrase: passphrase,
      path: outputPath
    }), locale);
  }

  backupImport(passphrase: string, inputPath: string, locale?: string): string {
    return this.rpc.call('backup.import', this.human({
      passphrase: passphrase,
      path: inputPath
    }), locale);
  }

  configReset(locale?: string): string {
    return this.rpc.call('config.reset', this.human({}), locale);
  }

  openAccessStatus(locale?: string): string {
    return this.rpc.call('open_access.status', this.human({}), locale);
  }

  openAccessSet(cfg: FlxOpenAccessConfig, httpOnly: boolean, locale?: string): string {
    return this.rpc.call('open_access.set', this.human({
      stdio_enabled: httpOnly ? false : cfg.stdioEnabled,
      http_enabled: cfg.httpEnabled,
      http_port: cfg.httpPort,
      timeout_sec: cfg.timeoutSec,
      http_lan_circles: cfg.httpLanCircles
    }), locale);
  }
}
