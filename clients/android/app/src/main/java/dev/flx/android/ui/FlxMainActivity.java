// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.net.VpnService;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.model.FlxWave3031Store;
import dev.flx.android.vpn.FlxVpnService;
import java.io.File;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Unified native Android Activity for flx V1:
 * - Pure-neutral dual-theme (`system | light | dark`) zero-FOUC system bar sync.
 * - Responsive Tablet sidebar (`Home / Proxy / Mesh` + footer `Feedback / Settings`)
 *   and Phone 5-tab bottom bar (`Home / Proxy / Mesh / Feedback / Settings`).
 * - Real `VpnService`, SAF `.flxbackup` export/import, QR scanner, and `MeshLocalServer`.
 */
public final class FlxMainActivity extends Activity {
    private static final int REQ_VPN_PREPARE = 1001;
    private static final int REQ_PICK_FILE = 1002;
    private static final int REQ_SCAN_QR = 1003;
    private static final int REQ_SAF_EXPORT_BACKUP = 1004;
    private static final int REQ_SAF_IMPORT_BACKUP = 1005;

    private FlxStateStore store;
    private MeshLocalServer localServer;
    private FlxMeshController meshController;
    private FlxWave3031Controller wave3031Controller;
    private final V1RuntimeState v1State = new V1RuntimeState();
    private final ExecutorService io = Executors.newCachedThreadPool();
    private final Handler main = new Handler(Looper.getMainLooper());

    private int currentTab = 0; // 0=home, 1=proxy, 2=mesh, 3=feedback, 4=settings
    private String pendingSendEndpoint = "";
    private String pendingSendPin = "";

    private final BroadcastReceiver vpnReceiver = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) { renderUi(); }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        store = new FlxStateStore(this);
        FlxPalette.syncSystemBars(this, resolvePalette());
        super.onCreate(savedInstanceState);

        File recvDir = new File(getFilesDir(), "received");
        localServer = new MeshLocalServer(recvDir);
        meshController = new FlxMeshController(this, store, localServer, io, main, this::renderUi);
        wave3031Controller = new FlxWave3031Controller(this, store, new FlxWave3031Store(this), io, main, this::renderUi);
        localServer.setListener((filename, sizeBytes, blake3, sha256, savedPath) -> {
            store.addTransfer(new FlxStateStore.TransferRecord(
                "recv", filename, sizeBytes, blake3, sha256, "web_share", true, System.currentTimeMillis()
            ));
            meshController.setStatusNote("RECV OK " + filename + " (" + sizeBytes + " B) BLAKE3:" + blake3.substring(0, 12));
        });

        handleIncomingIntent(getIntent());
        renderUi();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleIncomingIntent(intent);
        renderUi();
    }

    @Override
    protected void onStart() {
        super.onStart();
        IntentFilter filter = new IntentFilter(FlxVpnService.ACTION_STATE_CHANGED);
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(vpnReceiver, filter, Context.RECEIVER_NOT_EXPORTED);
        } else {
            registerReceiver(vpnReceiver, filter);
        }
    }

    @Override
    protected void onStop() {
        super.onStop();
        try { unregisterReceiver(vpnReceiver); } catch (Exception ignored) { }
    }

    @Override
    protected void onDestroy() {
        if (localServer != null) localServer.stop();
        io.shutdownNow();
        super.onDestroy();
    }

    private void handleIncomingIntent(Intent intent) {
        if (intent == null) return;
        String tab = intent.getStringExtra("tab");
        if ("home".equals(tab)) currentTab = 0;
        else if ("nodes".equals(tab) || "proxy".equals(tab)) currentTab = 1;
        else if ("mesh".equals(tab)) currentTab = 2;
        else if ("feedback".equals(tab)) currentTab = 3;
        else if ("settings".equals(tab)) currentTab = 4;

        if (intent.getBooleanExtra("start_local_server", false)) {
            meshController.startLocalPairingServer();
        }
        String autoPeer = intent.getStringExtra("pair_input");
        String autoPin = intent.getStringExtra("pair_pin");
        if (autoPeer != null && !autoPeer.isEmpty()) {
            currentTab = 2;
            meshController.probeAndPair(autoPeer, autoPin == null ? "" : autoPin);
        }
        if (Intent.ACTION_SEND.equals(intent.getAction())) {
            String shared = intent.getStringExtra(Intent.EXTRA_TEXT);
            if (shared != null && !shared.trim().isEmpty()) {
                if (shared.trim().startsWith("flx://pair?")) {
                    currentTab = 2;
                    meshController.probeAndPair(shared.trim(), "");
                } else {
                    currentTab = 1;
                    importNodesOrSubscription(shared.trim());
                }
            }
        } else if (Intent.ACTION_VIEW.equals(intent.getAction()) && intent.getData() != null) {
            String uri = intent.getData().toString();
            if (uri.startsWith("flx://pair?") || uri.startsWith("flx://share?")) {
                currentTab = 2;
                meshController.probeAndPair(uri, "");
            }
        }
    }

    private FlxPalette resolvePalette() {
        return FlxPalette.resolve(store.getThemeId(), FlxPalette.isSystemDark(this));
    }

    private boolean isTabletLayout() {
        return getResources().getConfiguration().smallestScreenWidthDp >= 600;
    }

    private void renderUi() {
        FlxPalette p = resolvePalette();
        FlxStrings s = FlxStrings.resolve(store.getLocaleId());
        FlxPalette.syncSystemBars(this, p);

        if (isTabletLayout()) {
            LinearLayout row = new LinearLayout(this);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setBackgroundColor(p.bgCanvas);
            row.addView(FlxV1Panels.buildTabletSidebar(this, p, s, currentTab, idx -> { currentTab = idx; renderUi(); }));
            View div = new View(this);
            div.setBackgroundColor(p.borderHairline);
            div.setLayoutParams(new LinearLayout.LayoutParams(1, LinearLayout.LayoutParams.MATCH_PARENT));
            row.addView(div);
            row.addView(buildMainPane(p, s, true));
            setContentView(row);
            return;
        }

        LinearLayout shell = new LinearLayout(this);
        shell.setOrientation(LinearLayout.VERTICAL);
        shell.setBackgroundColor(p.bgCanvas);
        shell.addView(buildMainPane(p, s, false));
        View div = new View(this);
        div.setBackgroundColor(p.borderHairline);
        div.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 1));
        shell.addView(div);
        shell.addView(FlxV1Panels.buildPhoneBottomNav(this, p, s, currentTab, idx -> { currentTab = idx; renderUi(); }));
        setContentView(shell);
    }

    private View buildMainPane(FlxPalette p, FlxStrings s, boolean tablet) {
        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(tablet
            ? new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f)
            : new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));

        LinearLayout topBar = new LinearLayout(this);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(FlxUiKit.dp(this, 18), FlxUiKit.dp(this, 14), FlxUiKit.dp(this, 18), FlxUiKit.dp(this, 10));

        ImageView brandIcon = new ImageView(this);
        brandIcon.setImageResource(p.isLightSurface ? dev.flx.android.R.drawable.ic_launcher_light : dev.flx.android.R.drawable.ic_launcher);
        LinearLayout.LayoutParams biLp = new LinearLayout.LayoutParams(FlxUiKit.dp(this, 22), FlxUiKit.dp(this, 22));
        biLp.rightMargin = FlxUiKit.dp(this, 8);
        brandIcon.setLayoutParams(biLp);
        topBar.addView(brandIcon);

        TextView brand = FlxUiKit.heading(this, p, "flx", 20);
        brand.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        topBar.addView(brand);

        boolean active = FlxVpnService.isTunnelActive();
        topBar.addView(FlxUiKit.monoBadge(
            this, p, active ? s.t("home.connected") : s.t("home.disconnected"),
            active ? p.statusSuccessSoft : p.bgSubtle, active ? p.statusSuccess : p.textSecondary
        ));
        col.addView(topBar);

        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        LinearLayout contentWrap = new LinearLayout(this);
        contentWrap.setOrientation(LinearLayout.VERTICAL);
        contentWrap.setPadding(FlxUiKit.dp(this, 16), FlxUiKit.dp(this, 4), FlxUiKit.dp(this, 16), FlxUiKit.dp(this, 16));
        contentWrap.addView(buildCurrentTab(p, s));
        scroll.addView(contentWrap);
        col.addView(scroll);
        return col;
    }

    private FlxV1Panels.V1Callbacks v1Callbacks() {
        return new FlxV1Panels.V1Callbacks() {
            @Override public void onExportBackupSaf() { launchSafBackupExport(); }
            @Override public void onImportBackupSaf() { launchSafBackupImport(); }
            @Override public void onResetPreferences() {
                store.setRoutingMode("rule");
                store.setThemeId("system");
                v1State.lastBackupStatus = "Preferences reset (config.reset)";
                renderUi();
            }
            @Override public void onStateChanged() { renderUi(); }
        };
    }

    private View buildCurrentTab(FlxPalette p, FlxStrings s) {
        if (currentTab == 0) {
            return HomeTabView.build(this, p, s, store, wave3031Controller.getStore().getActiveExitSummary(), new HomeTabView.Callbacks() {
                @Override public void onToggleVpn() { toggleVpn(); }
                @Override public void onSelectMode(String mode) { store.setRoutingMode(mode); renderUi(); }
                @Override public void onPingActiveNode() { pingNodes(true); }
                @Override public void onOpenNodesTab() { currentTab = 1; renderUi(); }
            });
        }
        if (currentTab == 1) {
            return NodesTabView.build(this, p, s, store, wave3031Controller, new NodesTabView.Callbacks() {
                @Override public void onImportInput(String rawInput) { importNodesOrSubscription(rawInput); }
                @Override public void onScanQr() { launchQrScanner(s); }
                @Override public void onPingAll() { pingNodes(false); }
                @Override public void onSelectNode(String nodeId) { store.setSelectedNodeId(nodeId); renderUi(); }
                @Override public void onRemoveNode(String nodeId) { store.removeNode(nodeId); renderUi(); }
            });
        }
        if (currentTab == 2) {
            return MeshTabView.build(this, p, s, store, localServer, meshController.getStatusNote(), wave3031Controller, new MeshTabView.Callbacks() {
                @Override public void onProbeAndPair(String input, String pin) { meshController.probeAndPair(input, pin); }
                @Override public void onGenerateLocalPair() { meshController.startLocalPairingServer(); }
                @Override public void onCopyLocalPair(String text) { meshController.copyToClipboard(text); }
                @Override public void onPickFileToSend(String ep, String pin) { openFilePicker(ep, pin); }
                @Override public void onReceiveFromPeer(String ep, String pin) { meshController.receiveFileFromPeer(ep, pin); }
            });
        }
        if (currentTab == 3) {
            return FlxV1Panels.buildZeroTabFeedbackView(this, p, v1State, v1Callbacks());
        }
        return SettingsTabView.build(this, p, s, store, wave3031Controller, v1State, v1Callbacks(), new SettingsTabView.Callbacks() {
            @Override public void onSelectLocale(String localeId) { store.setLocaleId(localeId); renderUi(); }
            @Override public void onSelectTheme(String themeId) { store.setThemeId(themeId); renderUi(); }
        });
    }

    private void toggleVpn() {
        if (FlxVpnService.isTunnelActive()) {
            Intent stop = new Intent(this, FlxVpnService.class);
            stop.setAction(FlxVpnService.ACTION_STOP);
            startService(stop);
            return;
        }
        Intent prep = VpnService.prepare(this);
        if (prep != null) startActivityForResult(prep, REQ_VPN_PREPARE);
        else startVpnService();
    }

    private void startVpnService() {
        FlxNode active = store.getSelectedNode();
        Intent start = new Intent(this, FlxVpnService.class);
        start.setAction(FlxVpnService.ACTION_START);
        start.putExtra(FlxVpnService.EXTRA_MODE, store.getRoutingMode());
        start.putExtra(FlxVpnService.EXTRA_NODE_NAME, active != null ? active.name : "flx");
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) startForegroundService(start);
        else startService(start);
    }

    private void launchSafBackupExport() {
        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType(FlxV1Models.BACKUP_MIME_TYPE);
        intent.putExtra(Intent.EXTRA_TITLE, "flx-backup." + FlxV1Models.BACKUP_EXTENSION);
        startActivityForResult(intent, REQ_SAF_EXPORT_BACKUP);
    }

    private void launchSafBackupImport() {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        startActivityForResult(intent, REQ_SAF_IMPORT_BACKUP);
    }

    private void importNodesOrSubscription(String raw) {
        io.submit(() -> {
            try {
                List<FlxNode> imported = (raw.startsWith("http://") || raw.startsWith("https://"))
                    ? FlxNode.fetchSubscription(raw, "")
                    : FlxNode.parseNodesPayload(raw, "Manual");
                if (raw.startsWith("http") && !imported.isEmpty()) store.addSubscriptionUrl(raw);
                if (!imported.isEmpty()) store.addNodes(imported);
                int count = imported.size();
                main.post(() -> {
                    Toast.makeText(this, count > 0 ? ("Imported " + count + " node(s)") : "No valid nodes found", Toast.LENGTH_SHORT).show();
                    renderUi();
                });
            } catch (Exception e) {
                main.post(() -> Toast.makeText(this, "Import error: " + e.getMessage(), Toast.LENGTH_SHORT).show());
            }
        });
    }

    private void pingNodes(boolean onlySelected) {
        io.submit(() -> {
            List<FlxNode> nodes = store.getNodes();
            String selId = store.getSelectedNodeId();
            for (FlxNode n : nodes) {
                if (!onlySelected || n.id.equals(selId)) n.rttMs = FlxNode.measureTcpRttMs(n.server, n.port, 2500);
            }
            store.saveNodes(nodes);
            main.post(this::renderUi);
        });
    }

    private void launchQrScanner(FlxStrings s) {
        try {
            Intent scan = new Intent("com.google.zxing.client.android.SCAN");
            scan.putExtra("SCAN_MODE", "QR_CODE_MODE");
            startActivityForResult(scan, REQ_SCAN_QR);
        } catch (Exception e) {
            Toast.makeText(this, s.t("nodes.qr_hint"), Toast.LENGTH_LONG).show();
        }
    }

    private void openFilePicker(String endpointInput, String pin) {
        pendingSendEndpoint = endpointInput;
        pendingSendPin = pin;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        startActivityForResult(intent, REQ_PICK_FILE);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQ_VPN_PREPARE && resultCode == RESULT_OK) {
            startVpnService();
        } else if (requestCode == REQ_PICK_FILE && resultCode == RESULT_OK && data != null && data.getData() != null) {
            meshController.sendUriToPeer(data.getData(), pendingSendEndpoint, pendingSendPin);
        } else if (requestCode == REQ_SCAN_QR && resultCode == RESULT_OK && data != null) {
            String scanned = data.getStringExtra("SCAN_RESULT");
            if (scanned != null && !scanned.trim().isEmpty()) importNodesOrSubscription(scanned.trim());
        } else if (requestCode == REQ_SAF_EXPORT_BACKUP && resultCode == RESULT_OK && data != null && data.getData() != null) {
            String rpc = FlxV1Models.buildBackupExportRpc(data.getData().toString());
            v1State.lastBackupStatus = "SAF Export queued: " + rpc;
            renderUi();
        } else if (requestCode == REQ_SAF_IMPORT_BACKUP && resultCode == RESULT_OK && data != null && data.getData() != null) {
            String rpc = FlxV1Models.buildBackupImportRpc(data.getData().toString());
            v1State.lastBackupStatus = "SAF Import queued: " + rpc;
            renderUi();
        }
    }
}
