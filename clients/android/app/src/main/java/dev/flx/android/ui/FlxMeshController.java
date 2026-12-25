// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.os.Handler;
import android.provider.OpenableColumns;
import android.widget.Toast;
import dev.flx.android.mesh.FlxMeshVirtualLan;
import dev.flx.android.mesh.Fxt1TransferClient;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.mesh.SovereignTransferClient;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.vpn.FlxVpnService;
import java.io.File;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.ExecutorService;

/**
 * Coordinates async peer discovery, local pairing server lifecycle, and verified file transfers.
 */
public final class FlxMeshController {
    private final Context ctx;
    private final FlxStateStore store;
    private final MeshLocalServer localServer;
    private final ExecutorService io;
    private final Handler main;
    private final Runnable onUiDirty;
    private volatile String statusNote = "";

    public FlxMeshController(
        Context ctx,
        FlxStateStore store,
        MeshLocalServer localServer,
        ExecutorService io,
        Handler main,
        Runnable onUiDirty
    ) {
        this.ctx = ctx;
        this.store = store;
        this.localServer = localServer;
        this.io = io;
        this.main = main;
        this.onUiDirty = onUiDirty;
    }

    public String getStatusNote() {
        return statusNote;
    }

    public void setStatusNote(String note) {
        this.statusNote = note;
        main.post(onUiDirty);
    }

    public void startLocalPairingServer() {
        io.submit(() -> {
            try {
                PairingCodec.PairingSession sess = localServer.startOrRefresh(18443);
                setStatusNote("LISTENING " + sess.host + ":" + sess.port + "  PIN:" + sess.pin);
            } catch (Exception e) {
                setStatusNote("SERVER ERR: " + e.getMessage());
            }
        });
    }

    public void probeAndPair(String input, String pin) {
        io.submit(() -> {
            try {
                PairingCodec.PairingSession sess = PairingCodec.parseInput(input, pin);
                SovereignTransferClient.DiscoveryResult res = SovereignTransferClient.probePeer(sess.host, sess.port);
                store.savePeer(sess.host + ":" + sess.port, sess.pin, res.peerName, sess.shortCode);
                String safeSlug = (res.peerName == null || res.peerName.isEmpty()) ? "peer-device" : res.peerName;
                String peerFp = sess.pubkeyHex.isEmpty() ? sess.routingTagHex : sess.pubkeyHex;
                FlxMeshVirtualLan.VirtualPeer vp = FlxVpnService.getVirtualLan()
                    .upsertConnectedPeer(sess.shortCode, safeSlug, peerFp, sess.host, sess.port);
                setStatusNote(res.reachable
                    ? ("PAIRED " + vp.fqdn + " (" + vp.virtualIp + ", " + res.rttMs + " ms, " + res.protocol + ")")
                    : ("VERIFIED CODE " + sess.shortCode + " -> " + vp.virtualIp + " (offline: " + res.detail + ")"));
            } catch (Exception e) {
                setStatusNote("PAIR ERR: " + e.getMessage());
            }
        });
    }

    public void sendUriToPeer(Uri uri, String endpointInput, String pin) {
        io.submit(() -> {
            try {
                PairingCodec.PairingSession sess = PairingCodec.parseInput(
                    endpointInput.isEmpty() ? store.getPeerEndpoint() : endpointInput,
                    pin.isEmpty() ? store.getPeerPin() : pin
                );
                String name = queryDisplayName(uri);
                byte[] bytes;
                try (InputStream is = ctx.getContentResolver().openInputStream(uri)) {
                    bytes = SovereignTransferClient.readStreamBytes(is);
                }
                SovereignTransferClient.TransferOutcome out = SovereignTransferClient.uploadWebShare(
                    sess.host, sess.port, sess.pin, name, bytes
                );
                recordOutcome("send", out);
            } catch (Exception e) {
                setStatusNote("SEND ERR: " + e.getMessage());
            }
        });
    }

    public void sendProbeBytesToPeer(String endpointInput, String pin, String filename, String payloadText, boolean useFxt1) {
        io.submit(() -> {
            try {
                PairingCodec.PairingSession sess = PairingCodec.parseInput(
                    endpointInput.isEmpty() ? store.getPeerEndpoint() : endpointInput,
                    pin.isEmpty() ? store.getPeerPin() : pin
                );
                byte[] bytes = payloadText.getBytes(StandardCharsets.UTF_8);
                SovereignTransferClient.TransferOutcome out = useFxt1
                    ? Fxt1TransferClient.sendFile(sess.host, sess.port, filename, bytes)
                    : SovereignTransferClient.uploadWebShare(sess.host, sess.port, sess.pin, filename, bytes);
                recordOutcome("send", out);
            } catch (Exception e) {
                setStatusNote("SEND ERR: " + e.getMessage());
            }
        });
    }

    public void receiveFileFromPeer(String endpointInput, String pin) {
        io.submit(() -> {
            try {
                PairingCodec.PairingSession sess = PairingCodec.parseInput(
                    endpointInput.isEmpty() ? store.getPeerEndpoint() : endpointInput,
                    pin.isEmpty() ? store.getPeerPin() : pin
                );
                File recvDir = new File(ctx.getFilesDir(), "received");
                SovereignTransferClient.TransferOutcome out = SovereignTransferClient.downloadWebShare(
                    sess.host, sess.port, sess.pin, recvDir
                );
                recordOutcome("recv", out);
            } catch (Exception e) {
                setStatusNote("RECV ERR: " + e.getMessage());
            }
        });
    }

    public void disconnectPeerKeepRecord() {
        String tag = store.getPeerTag();
        if (!tag.isEmpty()) {
            FlxVpnService.getVirtualLan().disconnectPeer(tag);
        }
        store.setPeerLifecycleState(FlxMeshVirtualLan.PeerState.DISCONNECTED.name());
        setStatusNote("PEER DISCONNECTED (record kept for instant reconnect)");
    }

    public void reconnectSavedPeer() {
        String tag = store.getPeerTag();
        if (!tag.isEmpty()) {
            FlxVpnService.getVirtualLan().reconnectPeer(tag);
        }
        store.setPeerLifecycleState(FlxMeshVirtualLan.PeerState.CONNECTED.name());
        setStatusNote("PEER RECONNECTED [" + tag + "]");
    }

    public void forgetSavedPeer() {
        String tag = store.getPeerTag();
        if (!tag.isEmpty()) {
            FlxVpnService.getVirtualLan().forgetPeer(tag);
        }
        store.forgetSavedPeer();
        setStatusNote("PEER FORGOTTEN (trust & MagicDNS revoked)");
    }

    public void copyToClipboard(String text) {
        ClipboardManager cm = (ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm != null) {
            cm.setPrimaryClip(ClipData.newPlainText("flx_pair", text));
            String msg = FlxStrings.resolve(store.getLocaleId()).t("common.copied");
            main.post(() -> Toast.makeText(ctx, msg, Toast.LENGTH_SHORT).show());
        }
    }

    private void recordOutcome(String direction, SovereignTransferClient.TransferOutcome out) {
        store.addTransfer(new FlxStateStore.TransferRecord(
            direction, out.filename, out.sizeBytes, out.blake3Hex, out.sha256Hex,
            out.protocol, out.ok, System.currentTimeMillis()
        ));
        String prefix = ("send".equals(direction) ? "SEND " : "RECV ") + (out.ok ? "OK " : "ERR ");
        setStatusNote(prefix + out.filename + " (" + out.sizeBytes + " B) " + out.message);
    }

    private String queryDisplayName(Uri uri) {
        try (Cursor c = ctx.getContentResolver().query(uri, null, null, null, null)) {
            if (c != null && c.moveToFirst()) {
                int idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (idx >= 0) {
                    String n = c.getString(idx);
                    if (n != null && !n.isEmpty()) {
                        return n;
                    }
                }
            }
        } catch (Exception ignored) {
            // Fallback below.
        }
        String last = uri.getLastPathSegment();
        return last == null ? "phone-file.bin" : last;
    }
}
