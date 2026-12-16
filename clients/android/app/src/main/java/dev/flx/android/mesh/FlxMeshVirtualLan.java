// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.mesh;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Sovereign `100.64.0.0/10` CGNAT deterministic IPAM, `.flx` MagicDNS resolver,
 * permanent one-device-one-code identity, 3-state peer lifecycle
 * (`CONNECTED` | `DISCONNECTED` | `FORGOTTEN`), and `sovereign.transfer.v1` helper.
 */
public final class FlxMeshVirtualLan {
    public static final String CGNAT_NETWORK = "100.64.0.0";
    public static final int CGNAT_PREFIX_LEN = 10;
    public static final String MAGIC_DNS_IP = "100.100.100.100";
    public static final String MAGIC_DNS_TLD = "flx";
    public static final String DEFAULT_SCOPE = "flx-sovereign-default";

    private static final SecureRandom RNG = new SecureRandom();
    private static final String[] RESERVED_SLUGS = {"localhost", "flx", "magicdns", "in-addr", "arpa"};

    public enum PeerState {
        CONNECTED,
        DISCONNECTED,
        FORGOTTEN
    }

    public static final class PermanentIdentity {
        public final String deviceSlug;
        public final String pubkeyFingerprint;
        public final String virtualIp;
        public String shortCode;
        public final boolean permanent = true;
        public final long ttlSecs = 0L;

        public PermanentIdentity(String deviceSlug, String pubkeyFingerprint, String virtualIp, String shortCode) {
            this.deviceSlug = deviceSlug;
            this.pubkeyFingerprint = pubkeyFingerprint;
            this.virtualIp = virtualIp;
            this.shortCode = shortCode;
        }

        public String fqdn() {
            return deviceSlug + "." + MAGIC_DNS_TLD;
        }

        public String permanentUri() {
            return "flx://peer/" + pubkeyFingerprint + "?code=" + shortCode + "&vip=" + virtualIp + "&permanent=1";
        }
    }

    public static final class VirtualPeer {
        public final String peerId;
        public final String slug;
        public final String fqdn;
        public final String pubkeyFingerprint;
        public final String virtualIp;
        public final String reversePtr;
        public final String endpointHost;
        public final int transferPort;
        public PeerState state;

        public VirtualPeer(
            String peerId,
            String slug,
            String pubkeyFingerprint,
            String virtualIp,
            String endpointHost,
            int transferPort,
            PeerState state
        ) {
            this.peerId = peerId;
            this.slug = slug;
            this.fqdn = slug + "." + MAGIC_DNS_TLD;
            this.pubkeyFingerprint = pubkeyFingerprint;
            this.virtualIp = virtualIp;
            this.reversePtr = formatIpv4Ptr(virtualIp);
            this.endpointHost = endpointHost;
            this.transferPort = transferPort;
            this.state = state;
        }
    }

    private final PermanentIdentity localIdentity;
    private final Map<String, VirtualPeer> peersById = new HashMap<>();
    private final Map<String, String> slugToPeerId = new HashMap<>();
    private final Map<String, String> ipToPeerId = new HashMap<>();

    public FlxMeshVirtualLan(String localDeviceName, String pubkeyFingerprint, String existingShortCode) {
        String slug = normalizeDeviceSlug(localDeviceName == null ? "android-device" : localDeviceName);
        if (slug == null) slug = "android-device";
        String fp = (pubkeyFingerprint == null || pubkeyFingerprint.isEmpty())
            ? randomHex(32)
            : pubkeyFingerprint.toLowerCase(Locale.US);
        String vip = deriveDeterministicCgnatV4(DEFAULT_SCOPE, fp, 0);
        String code = (existingShortCode == null || existingShortCode.isEmpty())
            ? derivePermanentShortCode(fp, 0)
            : existingShortCode.toUpperCase(Locale.US);
        this.localIdentity = new PermanentIdentity(slug, fp, vip, code);
    }

    public PermanentIdentity getLocalIdentity() {
        return localIdentity;
    }

    public synchronized String regeneratePermanentCode() {
        byte[] nonce = new byte[16];
        RNG.nextBytes(nonce);
        String digest = Blake3Hasher.hashHex(nonce);
        localIdentity.shortCode = formatEightHexCode(digest);
        return localIdentity.shortCode;
    }

    public synchronized VirtualPeer upsertConnectedPeer(
        String peerId,
        String deviceName,
        String pubkeyFingerprint,
        String endpointHost,
        int transferPort
    ) {
        String slug = normalizeDeviceSlug(deviceName);
        if (slug == null) {
            throw new IllegalArgumentException("Invalid MagicDNS device name: " + deviceName);
        }
        String existingOwner = slugToPeerId.get(slug);
        if (existingOwner != null && !existingOwner.equals(peerId)) {
            throw new IllegalStateException("MagicDNS slug already owned by " + existingOwner);
        }
        VirtualPeer existing = peersById.get(peerId);
        String vip = existing != null ? existing.virtualIp : allocateUniqueIp(peerId, pubkeyFingerprint);
        VirtualPeer peer = new VirtualPeer(
            peerId,
            slug,
            pubkeyFingerprint,
            vip,
            (endpointHost == null || endpointHost.isEmpty()) ? vip : endpointHost,
            transferPort > 0 ? transferPort : 18443,
            PeerState.CONNECTED
        );
        peersById.put(peerId, peer);
        slugToPeerId.put(slug, peerId);
        ipToPeerId.put(vip, peerId);
        return peer;
    }

    public synchronized boolean disconnectPeer(String peerId) {
        VirtualPeer p = peersById.get(peerId);
        if (p == null) return false;
        p.state = PeerState.DISCONNECTED;
        return true;
    }

    public synchronized boolean reconnectPeer(String peerId) {
        VirtualPeer p = peersById.get(peerId);
        if (p == null || p.state == PeerState.FORGOTTEN) return false;
        p.state = PeerState.CONNECTED;
        return true;
    }

    public synchronized boolean forgetPeer(String peerId) {
        VirtualPeer removed = peersById.remove(peerId);
        if (removed == null) return false;
        removed.state = PeerState.FORGOTTEN;
        slugToPeerId.remove(removed.slug);
        ipToPeerId.remove(removed.virtualIp);
        return true;
    }

    public synchronized VirtualPeer getPeer(String peerId) {
        return peersById.get(peerId);
    }

    public synchronized List<VirtualPeer> listPeers() {
        return new ArrayList<>(peersById.values());
    }

    public synchronized String resolveMagicDns(String rawHost) {
        if (rawHost == null) return null;
        String h = rawHost.trim().toLowerCase(Locale.US);
        if (h.endsWith(".")) h = h.substring(0, h.length() - 1);
        if (!h.endsWith("." + MAGIC_DNS_TLD)) return null;
        String slug = h.substring(0, h.length() - MAGIC_DNS_TLD.length() - 1);
        if (slug.equals(localIdentity.deviceSlug)) {
            return localIdentity.virtualIp;
        }
        String pid = slugToPeerId.get(slug);
        if (pid == null) return null;
        VirtualPeer peer = peersById.get(pid);
        return (peer != null && peer.state == PeerState.CONNECTED) ? peer.virtualIp : null;
    }

    public synchronized String resolveReversePtr(String ptrName) {
        if (ptrName == null) return null;
        String clean = ptrName.trim().toLowerCase(Locale.US);
        if (clean.endsWith(".")) clean = clean.substring(0, clean.length() - 1);
        String suffix = ".in-addr.arpa";
        if (!clean.endsWith(suffix)) return null;
        String[] parts = clean.substring(0, clean.length() - suffix.length()).split("\\.");
        if (parts.length != 4) return null;
        String ip = parts[3] + "." + parts[2] + "." + parts[1] + "." + parts[0];
        if (ip.equals(localIdentity.virtualIp)) {
            return localIdentity.fqdn();
        }
        String pid = ipToPeerId.get(ip);
        if (pid == null) return null;
        VirtualPeer peer = peersById.get(pid);
        return (peer != null && peer.state == PeerState.CONNECTED) ? peer.fqdn : null;
    }

    public SovereignTransferClient.TransferOutcome sendFileSovereignV1(
        String peerId,
        String filename,
        byte[] payload
    ) throws Exception {
        VirtualPeer peer = getPeer(peerId);
        if (peer == null || peer.state != PeerState.CONNECTED) {
            throw new IllegalStateException("Peer is not connected: " + peerId);
        }
        return Fxt1TransferClient.sendFile(peer.endpointHost, peer.transferPort, filename, payload);
    }

    private String allocateUniqueIp(String peerId, String pubkeyFingerprint) {
        for (int attempt = 0; attempt < 256; attempt++) {
            String candidate = deriveDeterministicCgnatV4(DEFAULT_SCOPE, pubkeyFingerprint, attempt);
            String owner = ipToPeerId.get(candidate);
            if ((owner == null || owner.equals(peerId)) && !candidate.equals(localIdentity.virtualIp)) {
                return candidate;
            }
        }
        throw new IllegalStateException("CGNAT 100.64.0.0/10 pool exhausted");
    }

    /**
     * Byte-for-byte aligned with `crates/flx-mesh/src/ipam.rs::derive_deterministic_cgnat_v4`.
     */
    public static String deriveDeterministicCgnatV4(String networkScope, String pubkeyFingerprint, int attempt) {
        byte[] prefix = "flx-mesh-ipam-v2:".getBytes(StandardCharsets.UTF_8);
        byte[] scopeBytes = networkScope.getBytes(StandardCharsets.UTF_8);
        byte[] fpBytes = pubkeyFingerprint.getBytes(StandardCharsets.UTF_8);
        byte[] zero = new byte[]{0};
        for (int subRound = 0; subRound < 4096; subRound++) {
            Blake3Hasher h = new Blake3Hasher();
            h.update(prefix, 0, prefix.length);
            h.update(scopeBytes, 0, scopeBytes.length);
            h.update(zero, 0, 1);
            h.update(fpBytes, 0, fpBytes.length);
            h.update(zero, 0, 1);
            byte[] rounds = ByteBuffer.allocate(8).putInt(attempt).putInt(subRound).array();
            h.update(rounds, 0, rounds.length);
            byte[] b = h.finalizeBytes();
            int oct1 = 64 | (b[0] & 0x3F);
            int oct2 = b[1] & 0xFF;
            int oct3 = 1 + ((b[2] & 0xFF) % 254);
            if (isValidCgnatHostOctets(100, oct1, oct2, oct3)) {
                return "100." + oct1 + "." + oct2 + "." + oct3;
            }
        }
        throw new IllegalStateException("Failed to derive valid CGNAT IPv4");
    }

    public static boolean isValidCgnatHostIp(String ip) {
        if (ip == null) return false;
        String[] p = ip.split("\\.", -1);
        if (p.length != 4) return false;
        try {
            return isValidCgnatHostOctets(
                Integer.parseInt(p[0]), Integer.parseInt(p[1]),
                Integer.parseInt(p[2]), Integer.parseInt(p[3])
            );
        } catch (NumberFormatException e) {
            return false;
        }
    }

    private static boolean isValidCgnatHostOctets(int o0, int o1, int o2, int o3) {
        if (o0 != 100 || (o1 & 0xC0) != 64) return false;
        if (o3 <= 0 || o3 >= 255) return false;
        if (o1 == 64 && o2 == 0) return false;
        if (o1 == 127 && o2 == 255) return false;
        return !(o1 == 100 && o2 == 100 && o3 == 100);
    }

    public static String normalizeDeviceSlug(String rawName) {
        if (rawName == null) return null;
        String trimmed = rawName.trim();
        if (trimmed.isEmpty() || trimmed.contains("..")) return null;
        StringBuilder sb = new StringBuilder();
        boolean prevDash = false;
        for (int i = 0; i < trimmed.length(); i++) {
            char ch = trimmed.charAt(i);
            if (ch < 0x20 || ch > 0x7E) return null;
            if ((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9')) {
                sb.append(Character.toLowerCase(ch));
                prevDash = false;
            } else if (ch == ' ' || ch == '-' || ch == '_') {
                if (!prevDash && sb.length() > 0) {
                    sb.append('-');
                    prevDash = true;
                }
            } else {
                return null;
            }
        }
        while (sb.length() > 0 && sb.charAt(sb.length() - 1) == '-') {
            sb.setLength(sb.length() - 1);
        }
        String slug = sb.toString();
        if (slug.isEmpty() || slug.length() > 63) return null;
        for (String reserved : RESERVED_SLUGS) {
            if (reserved.equals(slug)) return null;
        }
        return slug;
    }

    public static String formatIpv4Ptr(String ip) {
        String[] p = ip.split("\\.");
        return p.length == 4 ? (p[3] + "." + p[2] + "." + p[1] + "." + p[0] + ".in-addr.arpa") : "";
    }

    public static String derivePermanentShortCode(String pubkeyFingerprint, int generation) {
        byte[] input = ("flx-perm-code:" + pubkeyFingerprint + ":" + generation).getBytes(StandardCharsets.UTF_8);
        return formatEightHexCode(Blake3Hasher.hashHex(input));
    }

    private static String formatEightHexCode(String hex) {
        String up = hex.toUpperCase(Locale.US);
        String p = up.length() >= 8 ? up.substring(0, 8) : up;
        return p.length() == 8 ? (p.substring(0, 4) + "-" + p.substring(4, 8)) : p;
    }

    private static String randomHex(int byteLen) {
        byte[] raw = new byte[byteLen];
        RNG.nextBytes(raw);
        return Blake3Hasher.toHex(raw);
    }
}
