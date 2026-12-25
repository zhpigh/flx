// SPDX-License-Identifier: Apache-2.0

import { flx_engine_handle_rpc } from 'libflx_ohos_napi.so';
import {
  AUTO_FASTEST_OUTBOUND,
  FlxNodePolicy,
  FlxRuleCondition,
  FlxSubscriptionShareDecision,
  normalizeForegroundMode
} from '../model/FlxWave18Models';
import {
  FlxFeedbackChannel,
  FlxFeedbackKind,
  FlxOutagePolicy,
  FlxOutboundGroup,
  FlxOutboundGroupStrategy,
  FlxVpnShareMode
} from '../model/FlxWave3031Models';

/**
 * HarmonyOS NEXT N-API JSON-RPC 2.0 adapter aligned with `contracts/rpc-contract-vectors.json`.
 */
export class FlxHarmonyRpcClient {
  private engineHandle: bigint;
  private nextId: number = 0;

  constructor(engineHandle: bigint) {
    this.engineHandle = engineHandle;
  }

  private humanParams(extra: Record<string, Object>): Record<string, Object> {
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

  buildRequest(method: string, params: Record<string, Object>, locale?: string): string {
    this.nextId += 1;
    const req: Record<string, Object> = {
      jsonrpc: '2.0',
      id: this.nextId,
      method: method,
      params: params
    };
    if (locale) {
      req['locale'] = locale;
    }
    return JSON.stringify(req);
  }

  call(method: string, params: Record<string, Object> = {}, locale?: string): string {
    const reqJson = this.buildRequest(method, params, locale);
    if (this.engineHandle === 0n) {
      return '{"ok":false,"code":"NOT_READY","facts":{}}';
    }
    return flx_engine_handle_rpc(this.engineHandle, reqJson);
  }

  setMode(mode: string, locale?: string): string {
    return this.call('mode.set', this.humanParams({ mode: normalizeForegroundMode(mode) }), locale);
  }

  selectAutoFastest(locale?: string): string {
    return this.call('node.select', this.humanParams({ outbound: AUTO_FASTEST_OUTBOUND }), locale);
  }

  listRules(locale?: string): string {
    return this.call('rules.list', {}, locale);
  }

  upsertRule(id: string, condition: FlxRuleCondition, outbound: string, locale?: string): string {
    return this.call('rules.set', this.humanParams({
      action: 'upsert',
      id: id,
      condition: this.serializeCondition(condition),
      outbound: outbound
    }), locale);
  }

  setNodePolicy(policy: FlxNodePolicy, locale?: string): string {
    return this.call('rules.set', this.humanParams({
      action: 'set_node_policy',
      node_name: policy.nodeName,
      node_policy: {
        mode_override: policy.modeOverride,
        allow_only: policy.allowOnly.map((c) => this.serializeCondition(c)),
        direct_bypass: policy.directBypass.map((c) => this.serializeCondition(c))
      }
    }), locale);
  }

  testRule(target: string, app?: string, locale?: string): string {
    const params: Record<string, Object> = { target: target };
    if (app) {
      params['app'] = app;
    }
    return this.call('rules.test', params, locale);
  }

  createPermanentPair(customRelayUrl?: string, locale?: string): string {
    const extra: Record<string, Object> = {
      ttl_secs: 0,
      permanent: true,
      require_first_approval: true
    };
    if (customRelayUrl && customRelayUrl.trim().length > 0) {
      extra['relay_url'] = customRelayUrl.trim();
    }
    return this.call('pair.create', this.humanParams(extra), locale);
  }

  regeneratePair(locale?: string): string {
    return this.call('pair.regenerate', this.humanParams({ ttl_secs: 0, permanent: true }), locale);
  }

  approvePeer(peerId: string, approve: boolean, locale?: string): string {
    return this.call('pair.approve', this.humanParams({ peer_id: peerId, approve: approve }), locale);
  }

  disconnectPeerKeepRecord(peerId: string, locale?: string): string {
    return this.call('mesh.disconnect', this.humanParams({ peer_id: peerId, keep_record: true }), locale);
  }

  reconnectPeer(peerId: string, locale?: string): string {
    return this.call('mesh.reconnect', this.humanParams({ peer_id: peerId }), locale);
  }

  forgetPeer(peerId: string, locale?: string): string {
    return this.call('mesh.forget', this.humanParams({ peer_id: peerId }), locale);
  }

  decideSubscriptionShare(requestId: string, decision: FlxSubscriptionShareDecision, locale?: string): string {
    return this.call('sub.share.decide', this.humanParams({
      request_id: requestId,
      decision: decision,
      summary_only_default: true
    }), locale);
  }

  runNetworkRetest(locale?: string): string {
    return this.call('heal.run', this.humanParams({
      target: '127.0.0.1:443',
      timeout_ms: 1200,
      min_throughput_kbps: 1,
      client_plane: 'user'
    }), locale);
  }

  // Wave 31: Multi-Circle Hard Isolation
  circleList(locale?: string): string {
    return this.call('circle.list', this.humanParams({}), locale);
  }

  circleCreate(circleId: string, displayName: string, locale?: string): string {
    return this.call('circle.create', this.humanParams({
      circle_id: circleId,
      display_name: displayName
    }), locale);
  }

  circleToggle(circleId: string, enabled: boolean, locale?: string): string {
    return this.call('circle.toggle', this.humanParams({
      circle_id: circleId,
      enabled: enabled
    }), locale);
  }

  circleSetVpnShare(circleId: string, mode: FlxVpnShareMode, targetGroupId?: string, locale?: string): string {
    const extra: Record<string, Object> = { circle_id: circleId, mode: mode };
    if (targetGroupId && targetGroupId.trim().length > 0) {
      extra['target_group_id'] = targetGroupId.trim();
    }
    return this.call('circle.set_vpn_share', this.humanParams(extra), locale);
  }

  circleAddBridge(
    srcCircle: string,
    srcPeer: string,
    dstCircle: string,
    dstPeer: string,
    dstPort: number,
    locale?: string
  ): string {
    const port = Math.max(0, Math.min(65535, Math.trunc(dstPort)));
    return this.call('circle.add_bridge', this.humanParams({
      src_circle: srcCircle,
      src_peer: srcPeer,
      dst_circle: dstCircle,
      dst_peer: dstPeer,
      dst_port: port
    }), locale);
  }

  // Wave 31: Custom Outbound Groups & Concurrent Active Exits
  groupList(locale?: string): string {
    return this.call('group.list', this.humanParams({}), locale);
  }

  groupUpsert(group: FlxOutboundGroup, locale?: string): string {
    return this.call('group.upsert', this.humanParams({
      group_id: group.groupId,
      name: group.name,
      enabled: group.enabled,
      node_ids: group.nodeIds,
      strategy: group.strategy,
      outage_policy: group.outagePolicy,
      bindings: group.bindings
    }), locale);
  }

  groupToggle(groupId: string, enabled: boolean, locale?: string): string {
    return this.call('group.toggle', this.humanParams({ group_id: groupId, enabled: enabled }), locale);
  }

  groupDelete(groupId: string, locale?: string): string {
    return this.call('group.delete', this.humanParams({ group_id: groupId }), locale);
  }

  groupSelectPool(
    nodeIds: string[],
    strategy: FlxOutboundGroupStrategy = 'fastest',
    outagePolicy: FlxOutagePolicy = 'strict_hold',
    enabled: boolean = true,
    locale?: string
  ): string {
    return this.call('group.select_pool', this.humanParams({
      node_ids: nodeIds,
      strategy: strategy,
      outage_policy: outagePolicy,
      enabled: enabled
    }), locale);
  }

  routeActiveExits(locale?: string): string {
    return this.call('route.active_exits', this.humanParams({}), locale);
  }

  // Wave 30: Sovereign Feedback (Zero Silent Reporting)
  feedbackPreview(kind: FlxFeedbackKind, summary: string, includeEnv: boolean = true, locale?: string): string {
    return this.call('feedback.preview', this.humanParams({
      kind: kind,
      summary: summary,
      include_env: includeEnv
    }), locale);
  }

  feedbackSubmit(
    channel: FlxFeedbackChannel,
    userConsented: boolean,
    kind: FlxFeedbackKind,
    summary: string,
    fromPendingCrash: boolean = false,
    locale?: string
  ): string {
    return this.call('feedback.submit', this.humanParams({
      channel: channel,
      user_consented: userConsented,
      from_pending_crash: fromPendingCrash,
      kind: kind,
      summary: summary
    }), locale);
  }

  feedbackCrashPending(locale?: string): string {
    return this.call('feedback.crash_pending', this.humanParams({}), locale);
  }

  feedbackCrashDismiss(locale?: string): string {
    return this.call('feedback.crash_dismiss', this.humanParams({}), locale);
  }

  feedbackReportFriction(summary: string, locale?: string): string {
    return this.call('feedback.report_friction', this.humanParams({ summary: summary }), locale);
  }

  private serializeCondition(c: FlxRuleCondition): Record<string, Object> {
    const d: Record<string, Object> = { type: c.type };
    if (c.type === 'service_pack') d['id'] = c.value;
    else if (c.type === 'app_process') {
      d['name_or_bundle'] = c.value;
      d['include_children'] = c.includeChildren !== false;
    } else if (c.type === 'ip_cidr') d['cidr'] = c.value;
    else if (c.type === 'api_endpoint') {
      d['host'] = c.host ?? c.value;
      if (c.port !== undefined) d['port'] = c.port;
      if (c.pathPrefix) d['path_prefix'] = c.pathPrefix;
    } else if (c.type === 'process_and_target') {
      d['process'] = c.process ?? c.value;
      d['target_host'] = c.targetHost ?? '';
    } else {
      d['domain'] = c.value;
    }
    return d;
  }
}
