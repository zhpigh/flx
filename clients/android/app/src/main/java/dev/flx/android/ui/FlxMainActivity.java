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
import android.util.Log;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Toast;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.model.FlxWave3031Store;
import dev.flx.android.vpn.FlxVpnService;
import java.io.File;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Pixel-faithful `flx-design.html` Mobile Activity (`dev.flx.android`):
 * - Pure-neutral mirrored dual-theme (`system | light | dark`), zero shadows, 0.5dp hairlines.
 * - 4 screens (`Home / Proxy(Nodes|Rules) / Mesh / Settings`) + Feedback modal sheet.
 * - Real native `libflx_ffi.so` + `libflx_jni.so` probe on launch, `VpnService`, SAF `.flxbackup`.
 */
public final class FlxMainActivity extends Activity {
    private static final String TAG = "flx";
    private static final int REQ_VPN_PREPARE = 1001;
    private static final int REQ_PICK_FILE = 1002;
    private static final int REQ_SCAN_QR = 1003;
    private static final int REQ_SAF_EXPORT_BACKUP = 1004;
    private static final int REQ_SAF_IMPORT_BACKUP = 1005;

    private FlxStateStore store;
    private FlxRulesAuditStore rulesStore;
    private MeshLocalServer localServer;
    private FlxMeshController meshController;
    private FlxWave3031Controller wave3031Controller;
    private final V1RuntimeState v1State = new V1RuntimeState();
    private final ExecutorService io = Executors.newCachedThreadPool();
    private final Handler main = new Handler(Looper.getMainLooper());

    private int currentTab = 0; // 0=home, 1=proxy, 2=mesh, 4=settings (3=feedback modal)
    private String proxySubTab = "nodes";
    private String settingsSubPage = "";
    private String nodeSearchQuery = "";
    private String ruleProbeQuery = "";
    private String meshSearchQuery = "";
    private String meshStatusFilter = "all";
    private boolean meshCircleEnabled = true;
    private final Set<String> collapsedNodeGroups = new HashSet<>();
    private String pendingSendEndpoint = "";
    private String pendingSendPin = "";

    private final BroadcastReceiver vpnReceiver = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) { renderUi(); }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        store = new FlxStateStore(this);
        rulesStore = new FlxRulesAuditStore(this);

        FlxFfiBridge.ProbeResult ffi = FlxFfiBridge.probe();
        Log.i(TAG, "flx-ffi probe: nativeLoaded=" + ffi.nativeLoaded
            + " backend=" + ffi.backend + " lib=" + ffi.loadedLibrary
            + " abi=0x" + Integer.toHexString(ffi.abiVersion));
        if (ffi.nativeLoaded) {
            String l1 = FlxFfiBridge.l1SummaryJsonOrFallback();
            Log.i(TAG, "flx-ffi l1_summary len=" + (l1 != null ? l1.length() : 0));
        }
        rulesStore.appendLog("system", "ffi.probe",
            ffi.nativeLoaded ? (ffi.backend + " \u00B7 " + ffi.loadedLibrary) : ("fallback \u00B7 " + ffi.fallbackReason));

        File recvDir = new File(getFilesDir(), "received");
        localServer = new MeshLocalServer(recvDir);
        meshController = new FlxMeshController(this, store, localServer, io, main, this::renderUi);
        wave3031Controller = new FlxWave3031Controller(this, store, new FlxWave3031Store(this), io, main, this::renderUi);
        localServer.setListener((filename, sizeBytes, blake3, sha256, savedPath) -> {
            store.addTransfer(new FlxStateStore.TransferRecord(
                "recv", filename, sizeBytes, blake3, sha256, "web_share", true, System.currentTimeMillis()
            ));
            meshController.setStatusNote("RECV OK " + filename + " (" + sizeBytes + " B)");
        });

        handleIncomingIntent(getIntent());
        renderUi();
    }

    @Override protected void onNewIntent(Intent intent) { super.onNewIntent(intent); FlxSheets.dismissActive(); setIntent(intent); handleIncomingIntent(intent); renderUi(); }

    @Override
    protected void onStart() {
        super.onStart();
        IntentFilter filter = new IntentFilter(FlxVpnService.ACTION_STATE_CHANGED);
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(vpnReceiver, filter, Context.RECEIVER_NOT_EXPORTED);
        else registerReceiver(vpnReceiver, filter);
    }

    @Override protected void onStop() { super.onStop(); try { unregisterReceiver(vpnReceiver); } catch (Exception ignored) { } }
    @Override protected void onDestroy() { if (localServer != null) localServer.stop(); io.shutdownNow(); super.onDestroy(); }

    private void handleIncomingIntent(Intent intent) {
        if (intent == null) return;
        String tab = intent.getStringExtra("tab");
        if ("home".equals(tab)) currentTab = 0;
        else if ("nodes".equals(tab) || "proxy".equals(tab)) { currentTab = 1; proxySubTab = "nodes"; }
        else if ("rules".equals(tab)) { currentTab = 1; proxySubTab = "rules"; }
        else if ("mesh".equals(tab)) currentTab = 2;
        else if ("settings".equals(tab)) { currentTab = 4; settingsSubPage = ""; }
        String sub = intent.getStringExtra("settings_sub");
        if (sub != null && !sub.isEmpty()) { currentTab = 4; settingsSubPage = sub; }
        String themeArg = intent.getStringExtra("theme");
        if ("light".equals(themeArg) || "dark".equals(themeArg) || "system".equals(themeArg)) store.setThemeId(themeArg);
        if ("feedback".equals(tab)) main.post(() -> FlxSheets.showFeedbackModal(this, resolvePalette(), FlxStrings.resolve(store.getLocaleId()), v1State, v1Callbacks()));
        if (intent.getBooleanExtra("start_local_server", false)) meshController.startLocalPairingServer();
        String autoPeer = intent.getStringExtra("pair_input");
        String autoPin = intent.getStringExtra("pair_pin");
        if (autoPeer != null && !autoPeer.isEmpty()) { currentTab = 2; meshController.probeAndPair(autoPeer, autoPin == null ? "" : autoPin); }
        if (Intent.ACTION_SEND.equals(intent.getAction())) {
            String shared = intent.getStringExtra(Intent.EXTRA_TEXT);
            if (shared != null && !shared.trim().isEmpty()) {
                if (shared.trim().startsWith("flx://pair?")) { currentTab = 2; meshController.probeAndPair(shared.trim(), ""); }
                else { currentTab = 1; importNodesOrSubscription(shared.trim()); }
            }
        } else if (Intent.ACTION_VIEW.equals(intent.getAction()) && intent.getData() != null) {
            String uri = intent.getData().toString();
            if (uri.startsWith("flx://pair?") || uri.startsWith("flx://share?")) { currentTab = 2; meshController.probeAndPair(uri, ""); }
        }
    }

    private FlxPalette resolvePalette() { return FlxPalette.resolve(store.getThemeId(), FlxPalette.isSystemDark(this)); }
    private boolean isTabletLayout() { return getResources().getConfiguration().smallestScreenWidthDp >= 600; }

    private void onSelectNavTab(int idx) {
        if (idx == 3) { FlxSheets.showFeedbackModal(this, resolvePalette(), FlxStrings.resolve(store.getLocaleId()), v1State, v1Callbacks()); return; }
        if (idx == 4 && currentTab == 4) settingsSubPage = "";
        currentTab = idx;
        renderUi();
    }

    private void renderUi() {
        FlxPalette p = resolvePalette();
        FlxStrings s = FlxStrings.resolve(store.getLocaleId());

        if (isTabletLayout()) {
            LinearLayout row = new LinearLayout(this);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setBackgroundColor(p.bgCanvas);
            row.addView(FlxV1Panels.buildTabletSidebar(this, p, s, currentTab, this::onSelectNavTab));
            row.addView(FlxUiKit.vHairline(this, p));
            row.addView(buildMainPane(p, s, true));
            setContentView(row);
            FlxPalette.syncSystemBars(this, p);
            return;
        }

        LinearLayout shell = new LinearLayout(this);
        shell.setOrientation(LinearLayout.VERTICAL);
        shell.setBackgroundColor(p.bgCanvas);
        shell.addView(buildMainPane(p, s, false));
        shell.addView(FlxUiKit.hairline(this, p, 0));
        shell.addView(FlxV1Panels.buildPhoneBottomNav(this, p, s, currentTab, this::onSelectNavTab));
        setContentView(shell);
        FlxPalette.syncSystemBars(this, p);
    }

    private View buildMainPane(FlxPalette p, FlxStrings s, boolean tablet) {
        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(tablet
            ? new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f)
            : new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));

        col.addView(FlxSheets.buildNavHeader(this, p, s, currentTab, proxySubTab, settingsSubPage, new FlxSheets.HeaderActions() {
            @Override public void onScan() { launchQrScanner(s); }
            @Override public void onAddNode() { FlxSheets.showAddNodeSheet(FlxMainActivity.this, p, s, nodeCallbacks(p, s)); }
            @Override public void onAddRule() { FlxSheets.showAddRuleSheet(FlxMainActivity.this, p, s, proxyRuleCallbacks(p, s)); }
            @Override public void onPingAll() { pingNodes(false); }
            @Override public void onGeneratePair() { meshController.startLocalPairingServer(); }
            @Override public void onSelectProxySub(String sub) { proxySubTab = sub; renderUi(); }
            @Override public void onSettingsBack() { settingsSubPage = ""; renderUi(); }
        }));
        col.addView(FlxUiKit.hairline(this, p, 0));

        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        LinearLayout contentWrap = new LinearLayout(this);
        contentWrap.setOrientation(LinearLayout.VERTICAL);
        contentWrap.setPadding(FlxUiKit.dp(this, 14), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 14), FlxUiKit.dp(this, 20));
        contentWrap.addView(buildCurrentTab(p, s));
        scroll.addView(contentWrap);
        col.addView(scroll);
        return col;
    }

    private View buildCurrentTab(FlxPalette p, FlxStrings s) {
        if (currentTab == 0) {
            return HomeTabView.build(this, p, s, store, rulesStore, wave3031Controller.getStore().getCircles(),
                meshCircleEnabled, wave3031Controller.getStore().getActiveExitSummary(),
                new HomeTabView.Callbacks() {
                    @Override public void onToggleVpn() { toggleVpn(); }
                    @Override public void onOpenModeSheet() { FlxSheets.showModeSheet(FlxMainActivity.this, p, s, store, rulesStore, FlxMainActivity.this::renderUi); }
                    @Override public void onOpenScopeSheet() { FlxSheets.showExitNodeSheet(FlxMainActivity.this, p, s, store, FlxMainActivity.this::renderUi); }
                    @Override public void onOpenStrategySheet() { FlxSheets.showStrategySheet(FlxMainActivity.this, p, s, store, FlxMainActivity.this::renderUi); }
                    @Override public void onOpenExitSheet() { FlxSheets.showExitNodeSheet(FlxMainActivity.this, p, s, store, FlxMainActivity.this::renderUi); }
                    @Override public void onPingAll() { pingNodes(false); }
                    @Override public void onOpenProxyTab() { currentTab = 1; renderUi(); }
                    @Override public void onOpenMeshTab() { currentTab = 2; renderUi(); }
                    @Override public void onToggleCircleEnabled() { meshCircleEnabled = !meshCircleEnabled; renderUi(); }
                    @Override public void onTogglePeerConnected() { togglePeerLifecycle(); }
                    @Override public void onOpenPairSheet() { currentTab = 2; renderUi(); }
                });
        }
        if (currentTab == 1) {
            return "rules".equals(proxySubTab)
                ? ProxyRulesView.build(this, p, s, store, rulesStore, FlxVpnService.getRoutingEngine(), ruleProbeQuery, proxyRuleCallbacks(p, s))
                : NodesTabView.build(this, p, s, store, nodeSearchQuery, collapsedNodeGroups, wave3031Controller, nodeCallbacks(p, s));
        }
        if (currentTab == 2) {
            return MeshTabView.build(this, p, s, store, localServer, meshController.getStatusNote(),
                meshSearchQuery, meshStatusFilter, meshCircleEnabled, wave3031Controller,
                new MeshTabView.Callbacks() {
                    @Override public void onSearchChanged(String q) { meshSearchQuery = q; renderUi(); }
                    @Override public void onStatusFilterChanged(String f) { meshStatusFilter = f; renderUi(); }
                    @Override public void onToggleCircleEnabled() { meshCircleEnabled = !meshCircleEnabled; renderUi(); }
                    @Override public void onTogglePeerConnected() { togglePeerLifecycle(); }
                    @Override public void onForgetPeer() { meshController.forgetSavedPeer(); }
                    @Override public void onProbeAndPair(String i, String pin) { meshController.probeAndPair(i, pin); }
                    @Override public void onGenerateLocalPair() { meshController.startLocalPairingServer(); }
                    @Override public void onCopyLocalPair(String t) { meshController.copyToClipboard(t); }
                    @Override public void onPickFileToSend(String ep, String pin) { openFilePicker(ep, pin); }
                    @Override public void onReceiveFromPeer(String ep, String pin) { meshController.receiveFileFromPeer(ep, pin); }
                });
        }
        return SettingsTabView.build(this, p, s, store, rulesStore, settingsSubPage, v1State, v1Callbacks(),
            new SettingsTabView.Callbacks() {
                @Override public void onOpenSubPage(String sub) { settingsSubPage = sub; renderUi(); }
                @Override public void onSelectLocale(String loc) { store.setLocaleId(loc); rulesStore.appendLog("me", "locale.set", loc); renderUi(); }
                @Override public void onSelectTheme(String th) { store.setThemeId(th); rulesStore.appendLog("me", "theme.set", th); renderUi(); }
                @Override public void onClearLogs() { rulesStore.clearLogs(); renderUi(); }
            });
    }

    private NodesTabView.Callbacks nodeCallbacks(FlxPalette p, FlxStrings s) {
        return new NodesTabView.Callbacks() {
            @Override public void onSearchChanged(String q) { nodeSearchQuery = q; renderUi(); }
            @Override public void onToggleGroupExpand(String g) { if (!collapsedNodeGroups.remove(g)) collapsedNodeGroups.add(g); renderUi(); }
            @Override public void onOpenAddSheet() { FlxSheets.showAddNodeSheet(FlxMainActivity.this, p, s, this); }
            @Override public void onImportInput(String raw) { importNodesOrSubscription(raw); }
            @Override public void onScanQr() { launchQrScanner(s); }
            @Override public void onPingAll() { pingNodes(false); }
            @Override public void onSelectNode(String id) { store.setSelectedNodeId(id); store.setAutoSelectExit(false); rulesStore.appendLog("me", "node.select", id); renderUi(); }
            @Override public void onRemoveNode(String id) { store.removeNode(id); rulesStore.appendLog("me", "node.remove", id); renderUi(); }
        };
    }

    private ProxyRulesView.Callbacks proxyRuleCallbacks(FlxPalette p, FlxStrings s) {
        return new ProxyRulesView.Callbacks() {
            @Override public void onProbeDomainChanged(String q) { ruleProbeQuery = q; renderUi(); }
            @Override public void onOpenAddRuleSheet() { FlxSheets.showAddRuleSheet(FlxMainActivity.this, p, s, this); }
            @Override public void onAddRule(String mt, String val, String out) { rulesStore.addRule(mt, val, out); renderUi(); }
            @Override public void onToggleRule(String id) { rulesStore.toggleRule(id); renderUi(); }
            @Override public void onDeleteRule(String id) { rulesStore.deleteRule(id); renderUi(); }
            @Override public void onToggleBuiltinCnDirect() { rulesStore.setBuiltinCnDirectEnabled(!rulesStore.isBuiltinCnDirectEnabled()); renderUi(); }
        };
    }

    private FlxV1Panels.V1Callbacks v1Callbacks() {
        return new FlxV1Panels.V1Callbacks() {
            @Override public void onExportBackupSaf() { launchSaf(Intent.ACTION_CREATE_DOCUMENT, FlxV1Models.BACKUP_MIME_TYPE, "flx-backup." + FlxV1Models.BACKUP_EXTENSION, REQ_SAF_EXPORT_BACKUP); }
            @Override public void onImportBackupSaf() { launchSaf(Intent.ACTION_OPEN_DOCUMENT, "*/*", null, REQ_SAF_IMPORT_BACKUP); }
            @Override public void onResetPreferences() { store.setRoutingMode("rule"); store.setThemeId("system"); v1State.lastBackupStatus = "Preferences reset"; renderUi(); }
            @Override public void onStateChanged() { renderUi(); }
        };
    }

    private void togglePeerLifecycle() {
        if ("CONNECTED".equals(store.getPeerLifecycleState())) meshController.disconnectPeerKeepRecord();
        else meshController.reconnectSavedPeer();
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

    private void launchSaf(String action, String mime, String title, int reqCode) {
        try {
            Intent intent = new Intent(action);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType(mime);
            if (title != null) intent.putExtra(Intent.EXTRA_TITLE, title);
            startActivityForResult(intent, reqCode);
        } catch (Exception e) {
            Toast.makeText(this, "File picker unavailable", Toast.LENGTH_SHORT).show();
        }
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
                rulesStore.appendLog("me", "nodes.import", count + " node(s)");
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

    private void openFilePicker(String ep, String pin) {
        pendingSendEndpoint = ep;
        pendingSendPin = pin;
        launchSaf(Intent.ACTION_OPEN_DOCUMENT, "*/*", null, REQ_PICK_FILE);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQ_VPN_PREPARE && resultCode == RESULT_OK) startVpnService();
        else if (requestCode == REQ_PICK_FILE && resultCode == RESULT_OK && data != null && data.getData() != null)
            meshController.sendUriToPeer(data.getData(), pendingSendEndpoint, pendingSendPin);
        else if (requestCode == REQ_SCAN_QR && resultCode == RESULT_OK && data != null) {
            String scanned = data.getStringExtra("SCAN_RESULT");
            if (scanned != null && !scanned.trim().isEmpty()) importNodesOrSubscription(scanned.trim());
        } else if (requestCode == REQ_SAF_EXPORT_BACKUP && resultCode == RESULT_OK && data != null && data.getData() != null) {
            v1State.lastBackupStatus = "SAF Export queued: " + FlxV1Models.buildBackupExportRpc(data.getData().toString());
            renderUi();
        } else if (requestCode == REQ_SAF_IMPORT_BACKUP && resultCode == RESULT_OK && data != null && data.getData() != null) {
            v1State.lastBackupStatus = "SAF Import queued: " + FlxV1Models.buildBackupImportRpc(data.getData().toString());
            renderUi();
        }
    }
}
