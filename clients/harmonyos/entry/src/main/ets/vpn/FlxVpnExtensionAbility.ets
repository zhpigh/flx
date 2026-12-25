// SPDX-License-Identifier: Apache-2.0

import { vpnExtension, VpnExtensionAbility } from '@kit.NetworkKit';
import { Want } from '@kit.AbilityKit';
import {
  flx_engine_create,
  flx_engine_destroy,
  flx_tunnel_set_protect_callback,
  flx_tunnel_start_with_fd,
  flx_tunnel_stop
} from 'libflx_ohos_napi.so';

const FAKE_IP_GATEWAY = '198.18.0.1'; // +1
const FAKE_IP_DNS = '198.18.0.2';     // +2
const DEFAULT_MTU = 1400;

interface V1TunnelBootstrapConfig {
  routing_mode: string;
  shields_up: boolean;
  allow_exit_node: boolean;
  subnet_routes: string[];
  open_access_http_enabled: boolean;
  open_access_http_port: number;
  sub_fetch_via: string;
}

/**
 * HarmonyOS NEXT Phone / Tablet / 2in1 PC `VpnExtensionAbility`.
 * Creates the OS TUN descriptor via `@kit.NetworkKit`, wires V1 mesh stealth/exit/subnet
 * & HTTP Open Access parameters, and hands the fd to `libflx_ohos_napi.so` (`flx_core.h`).
 */
export default class FlxVpnExtensionAbility extends VpnExtensionAbility {
  private vpnConnection: vpnExtension.VpnConnection | null = null;
  private engineHandle: bigint = 0n;

  private buildNormalizedConfigJson(rawConfigJson?: string): string {
    if (rawConfigJson && rawConfigJson.trim().length > 2) {
      return rawConfigJson;
    }
    const defaults: V1TunnelBootstrapConfig = {
      routing_mode: 'rule',
      shields_up: false,
      allow_exit_node: false,
      subnet_routes: [],
      open_access_http_enabled: false,
      open_access_http_port: 7891,
      sub_fetch_via: 'auto'
    };
    return JSON.stringify(defaults);
  }

  async onCreate(want: Want): Promise<void> {
    const configJson = this.buildNormalizedConfigJson(want.parameters?.['flxConfigJson'] as string | undefined);
    const connection = vpnExtension.createVpnConnection(this.context);
    this.vpnConnection = connection;

    const vpnConfig: vpnExtension.VpnConfig = {
      addresses: [
        {
          address: { address: FAKE_IP_GATEWAY, family: 1 },
          prefixLength: 15
        }
      ],
      routes: [
        {
          interface: 'tun0',
          destination: { address: { address: '0.0.0.0', family: 1 }, prefixLength: 0 },
          gateway: { address: FAKE_IP_GATEWAY, family: 1 },
          hasGateway: true,
          isDefaultRoute: true
        }
      ],
      dnsAddresses: [FAKE_IP_DNS],
      mtu: DEFAULT_MTU,
      isIPv4Accepted: true,
      isIPv6Accepted: true,
      isInternal: false,
      isBlocking: false,
      blockedApplications: [this.context.extensionAbilityInfo.bundleName]
    };

    let tunFd = -1;
    try {
      tunFd = await connection.create(vpnConfig);
    } catch {
      return;
    }
    if (tunFd < 0) {
      return;
    }

    const handle = flx_engine_create(configJson);
    if (handle === 0n) {
      try {
        await connection.destroy();
      } catch {
        // Ignore cleanup failure when engine creation fails.
      }
      return;
    }
    this.engineHandle = handle;

    flx_tunnel_set_protect_callback(handle, (socketFd: number): number => {
      try {
        connection.protect(socketFd);
        return 0;
      } catch {
        return -1;
      }
    });

    const rc = flx_tunnel_start_with_fd(handle, tunFd, configJson);
    if (rc !== 0) {
      await this.teardown();
    }
  }

  async onDestroy(): Promise<void> {
    await this.teardown();
  }

  private async teardown(): Promise<void> {
    if (this.engineHandle !== 0n) {
      flx_tunnel_stop(this.engineHandle);
      flx_engine_destroy(this.engineHandle);
      this.engineHandle = 0n;
    }
    if (this.vpnConnection !== null) {
      try {
        await this.vpnConnection.destroy();
      } catch {
        // Ignore cleanup failure during teardown.
      }
      this.vpnConnection = null;
    }
  }
}
