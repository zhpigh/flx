// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.mesh;

import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.NetworkInterface;
import java.net.URLDecoder;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.Arrays;
import java.util.Base64;
import java.util.Collections;
import java.util.Enumeration;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Sovereign zero-relay-config pairing codec matching `crates/flx-mesh/src/pairing.rs`:
 * - Supports `flx://pair?relay=...&token=...&pub=...&exp=...` with domain-separated SHA-256.
 * - Supports direct LAN/USB endpoints (`host:port`, `http://host:port`, `flx://share?...`).
 * - Formats compact 16-hex short pairing codes (`XXXX-XXXX-XXXX-XXXX`).
 */
public final class PairingCodec {
    private static final SecureRandom RNG = new SecureRandom();

    public static final class PairingSession {
        public final String uri;
        public final String endpointUrl;
        public final String host;
        public final int port;
        public final String pin;
        public final String shortCode;
        public final String tokenFingerprintHex;
        public final String routingTagHex;
        public final String pubkeyHex;
        public final long expiresAtSec;

        public PairingSession(
            String uri,
            String endpointUrl,
            String host,
            int port,
            String pin,
            String shortCode,
            String tokenFingerprintHex,
            String routingTagHex,
            String pubkeyHex,
            long expiresAtSec
        ) {
            this.uri = uri;
            this.endpointUrl = endpointUrl;
            this.host = host;
            this.port = port;
            this.pin = pin;
            this.shortCode = shortCode;
            this.tokenFingerprintHex = tokenFingerprintHex;
            this.routingTagHex = routingTagHex;
            this.pubkeyHex = pubkeyHex;
            this.expiresAtSec = expiresAtSec;
        }
    }

    public static PairingSession createLocalSession(String host, int port, int ttlSecs) {
        byte[] rawToken = new byte[32];
        byte[] pubBytes = new byte[32];
        RNG.nextBytes(rawToken);
        RNG.nextBytes(pubBytes);

        String pin = String.format(Locale.US, "%06d", RNG.nextInt(1_000_000));
        long expiresAt = (System.currentTimeMillis() / 1000L) + ttlSecs;

        byte[] tokenFp = Blake3Hasher.domainSha256("flx-pair-fingerprint:", rawToken);
        byte[] wireAuth = Blake3Hasher.domainSha256("flx-relay-wire-auth:", rawToken);
        byte[] serverVerifier = Blake3Hasher.domainSha256("flx-relay-verifier:", wireAuth);
        byte[] routingTag = Arrays.copyOf(serverVerifier, 8);

        String routingTagHex = Blake3Hasher.toHex(routingTag);
        String tokenFpHex = Blake3Hasher.toHex(tokenFp);
        String pubHex = Blake3Hasher.toHex(pubBytes);
        String tokenB64 = Base64.getUrlEncoder().withoutPadding().encodeToString(rawToken);
        String endpoint = "http://" + host + ":" + port;
        String encodedEndpoint = percentEncode(endpoint);
        String uri = "flx://pair?relay=" + encodedEndpoint
            + "&token=" + tokenB64
            + "&pub=" + pubHex
            + "&exp=" + expiresAt;

        return new PairingSession(
            uri,
            endpoint,
            host,
            port,
            pin,
            formatShortCode(routingTagHex),
            tokenFpHex,
            routingTagHex,
            pubHex,
            expiresAt
        );
    }

    public static PairingSession parseInput(String rawInput, String optionalPin) {
        if (rawInput == null) {
            throw new IllegalArgumentException("Empty pairing input");
        }
        String trimmed = rawInput.trim();
        if (trimmed.isEmpty()) {
            throw new IllegalArgumentException("Empty pairing input");
        }
        String pin = optionalPin == null ? "" : optionalPin.trim();

        if (trimmed.startsWith("flx://pair?")) {
            return parsePairUri(trimmed, pin);
        }
        if (trimmed.startsWith("flx://share?")) {
            return parseShareUri(trimmed, pin);
        }
        if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) {
            return parseHttpEndpoint(trimmed, pin);
        }
        // Short code (XXXX-XXXX-XXXX-XXXX) or host:port
        if (trimmed.contains(":") && !trimmed.contains(" ")) {
            return parseHttpEndpoint("http://" + trimmed, pin);
        }
        String cleaned = trimmed.replace("-", "").replace(" ", "").toLowerCase(Locale.US);
        if (cleaned.matches("[0-9a-f]{12,16}")) {
            String host = "127.0.0.1";
            int port = 18443;
            return new PairingSession(
                trimmed,
                "http://" + host + ":" + port,
                host,
                port,
                pin,
                formatShortCode(cleaned),
                cleaned,
                cleaned,
                "",
                (System.currentTimeMillis() / 1000L) + 300
            );
        }
        throw new IllegalArgumentException("Unsupported pairing format");
    }

    private static PairingSession parsePairUri(String uri, String pin) {
        String query = uri.substring("flx://pair?".length());
        Map<String, String> params = parseQuery(query);
        String relayEnc = params.get("relay");
        String tokenB64 = params.get("token");
        String pubHex = params.get("pub");
        String expStr = params.get("exp");
        if (relayEnc == null || tokenB64 == null || pubHex == null || expStr == null) {
            throw new IllegalArgumentException("Missing required flx://pair parameter");
        }
        String endpoint = percentDecode(relayEnc);
        byte[] rawToken = Base64.getUrlDecoder().decode(tokenB64);
        if (rawToken.length < 16 || rawToken.length > 64) {
            throw new IllegalArgumentException("Invalid pairing token length");
        }
        byte[] pubBytes = Blake3Hasher.fromHex(pubHex);
        if (pubBytes == null || pubBytes.length != 32) {
            throw new IllegalArgumentException("Invalid Ed25519 public key");
        }
        long exp = Long.parseLong(expStr);
        long now = System.currentTimeMillis() / 1000L;
        if (exp <= now) {
            throw new IllegalArgumentException("Pairing URI expired");
        }
        byte[] tokenFp = Blake3Hasher.domainSha256("flx-pair-fingerprint:", rawToken);
        byte[] wireAuth = Blake3Hasher.domainSha256("flx-relay-wire-auth:", rawToken);
        byte[] serverVerifier = Blake3Hasher.domainSha256("flx-relay-verifier:", wireAuth);
        byte[] routingTag = Arrays.copyOf(serverVerifier, 8);
        String routingTagHex = Blake3Hasher.toHex(routingTag);

        HostPort hp = extractHostPort(endpoint);
        String resolvedPin = params.containsKey("pin") ? params.get("pin") : pin;
        return new PairingSession(
            uri,
            endpoint,
            hp.host,
            hp.port,
            resolvedPin == null ? "" : resolvedPin,
            formatShortCode(routingTagHex),
            Blake3Hasher.toHex(tokenFp),
            routingTagHex,
            pubHex.toLowerCase(Locale.US),
            exp
        );
    }

    private static PairingSession parseShareUri(String uri, String fallbackPin) {
        String query = uri.substring("flx://share?".length());
        Map<String, String> params = parseQuery(query);
        String host = params.getOrDefault("host", "127.0.0.1");
        int port = Integer.parseInt(params.getOrDefault("port", "18443"));
        String pin = params.getOrDefault("pin", fallbackPin);
        String endpoint = "http://" + host + ":" + port;
        String tag = Blake3Hasher.toHex(Arrays.copyOf(Blake3Hasher.sha256(endpoint.getBytes(StandardCharsets.UTF_8)), 8));
        return new PairingSession(
            uri, endpoint, host, port, pin, formatShortCode(tag), tag, tag, "",
            (System.currentTimeMillis() / 1000L) + 600
        );
    }

    private static PairingSession parseHttpEndpoint(String endpoint, String pin) {
        HostPort hp = extractHostPort(endpoint);
        String cleanUrl = "http://" + hp.host + ":" + hp.port;
        String tag = Blake3Hasher.toHex(Arrays.copyOf(Blake3Hasher.sha256(cleanUrl.getBytes(StandardCharsets.UTF_8)), 8));
        return new PairingSession(
            cleanUrl, cleanUrl, hp.host, hp.port, pin, formatShortCode(tag), tag, tag, "",
            (System.currentTimeMillis() / 1000L) + 600
        );
    }

    public static String formatShortCode(String hex) {
        if (hex == null) {
            return "";
        }
        String up = hex.replace("-", "").toUpperCase(Locale.US);
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < Math.min(up.length(), 16); i++) {
            if (i > 0 && i % 4 == 0) {
                sb.append('-');
            }
            sb.append(up.charAt(i));
        }
        return sb.toString();
    }

    public static String detectLocalIpv4() {
        try {
            Enumeration<NetworkInterface> ifaces = NetworkInterface.getNetworkInterfaces();
            if (ifaces == null) {
                return "127.0.0.1";
            }
            for (NetworkInterface nif : Collections.list(ifaces)) {
                if (!nif.isUp() || nif.isLoopback() || nif.isVirtual()) {
                    continue;
                }
                for (InetAddress addr : Collections.list(nif.getInetAddresses())) {
                    if (addr instanceof Inet4Address && !addr.isLoopbackAddress()) {
                        String ip = addr.getHostAddress();
                        if (ip != null && !ip.startsWith("198.18.")) {
                            return ip;
                        }
                    }
                }
            }
        } catch (Exception ignored) {
            // Fall back to loopback when LAN interface is unavailable.
        }
        return "127.0.0.1";
    }

    private static final class HostPort {
        final String host;
        final int port;

        HostPort(String host, int port) {
            this.host = host;
            this.port = port;
        }
    }

    private static HostPort extractHostPort(String url) {
        String rest = url;
        int schemeIdx = rest.indexOf("://");
        boolean isHttps = false;
        if (schemeIdx >= 0) {
            String scheme = rest.substring(0, schemeIdx).toLowerCase(Locale.US);
            isHttps = "https".equals(scheme) || "wss".equals(scheme);
            rest = rest.substring(schemeIdx + 3);
        }
        int slash = rest.indexOf('/');
        if (slash >= 0) {
            rest = rest.substring(0, slash);
        }
        int colon = rest.lastIndexOf(':');
        if (colon > 0) {
            String host = rest.substring(0, colon);
            int port = Integer.parseInt(rest.substring(colon + 1));
            if (port <= 0 || port > 65535) {
                throw new IllegalArgumentException("Invalid port");
            }
            return new HostPort(host, port);
        }
        return new HostPort(rest, isHttps ? 443 : 80);
    }

    private static Map<String, String> parseQuery(String query) {
        Map<String, String> map = new HashMap<>();
        for (String part : query.split("&")) {
            int eq = part.indexOf('=');
            if (eq > 0 && eq < part.length() - 1) {
                String k = part.substring(0, eq);
                String v = part.substring(eq + 1);
                if (map.containsKey(k)) {
                    throw new IllegalArgumentException("Duplicate parameter: " + k);
                }
                map.put(k, v);
            }
        }
        return map;
    }

    private static String percentEncode(String s) {
        try {
            return URLEncoder.encode(s, "UTF-8").replace("+", "%20");
        } catch (Exception e) {
            return s;
        }
    }

    private static String percentDecode(String s) {
        try {
            return URLDecoder.decode(s, "UTF-8");
        } catch (Exception e) {
            return s;
        }
    }
}
