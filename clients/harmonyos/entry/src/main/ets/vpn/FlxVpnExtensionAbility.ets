// SPDX-License-Identifier: Apache-2.0

import { vpnExtension, VpnExtensionAbility } from '@kit.NetworkKit';
import { Want } from '@kit.AbilityKit';
import * as flxNative from 'libflx_ohos_napi.so';

const FAKE_IP_GATEWAY = '198.18.0.1'; // +1
const FAKE_IP_DNS = '198.18.0.2';     // +2
const DEFAULT_MTU = 1400;

/**
 * HarmonyOS NEXT / PC / TV `VpnExtensionAbility`.
 * Creates the OS TUN descriptor via `@kit.NetworkKit` and hands the fd to the
 * shared Rust OHOS N-API library (`libflx_ohos_napi.so` -> `flx_core.h`).
 */
export default class FlxVpnExtensionAbility extends VpnExtensionAbility {
  private vpnConnection: vpnExtension.VpnConnection | null = null;
  private engineHandle: bigint = 0n;

  async onCreate(want: Want): Promise<void> {
    const configJson = (want.parameters?.['flxConfigJson'] as string | undefined) ?? '{}';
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
      blockedApplications: [this.context.abilityInfo.bundleName]
    };

    const tunFd = await connection.create(vpnConfig);
    if (tunFd < 0) {
      return;
    }

    const handle = flxNative.flx_engine_create(configJson);
    if (handle === 0n) {
      await connection.destroy();
      return;
    }
    this.engineHandle = handle;

    flxNative.flx_tunnel_set_protect_callback(handle, (socketFd: number): number => {
      connection.protect(socketFd);
      return 0;
    });

    const rc = flxNative.flx_tunnel_start_with_fd(handle, tunFd, configJson);
    if (rc !== 0) {
      await this.teardown();
    }
  }

  async onDestroy(): Promise<void> {
    await this.teardown();
  }

  private async teardown(): Promise<void> {
    if (this.engineHandle !== 0n) {
      flxNative.flx_tunnel_stop(this.engineHandle);
      flxNative.flx_engine_destroy(this.engineHandle);
      this.engineHandle = 0n;
    }
    if (this.vpnConnection !== null) {
      await this.vpnConnection.destroy();
      this.vpnConnection = null;
    }
  }
}
