// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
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
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;
import dev.flx.android.vpn.FlxVpnService;
import java.io.File;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Pixel-faithful `flx-design.html` Mobile Activity (`dev.flx.android`). */
public final class FlxMainActivity extends Activity {
    private static final String TAG = "flx";

    private FlxStateStore store;
    private FlxRulesAuditStore rulesStore;
    private MeshLocalServer localServer;
    private FlxMeshController meshController;
    private FlxWave3031Controller wave3031Controller;
    private final V1RuntimeState v1State = new V1RuntimeState();
    private final ExecutorService io = Executors.newCachedThreadPool();
    private final Handler main = new Handler(Looper.getMainLooper());
    private Runnable pendingSheetTask;

    private int currentTab = 0; // 0=home, 1=proxy, 2=mesh, 4=settings (3=feedback)
    private String proxySubTab = "nodes";
    private String settingsSubPage = "";
    private String nodeSearchQuery = "", nodeGroupFilter = "all", nodeSortMode = "default";
    private String ruleProbeQuery = "", ruleActionFilter = "all";
    private String meshSearchQuery = "", meshStatusFilter = "all";
    private String logActorFilter = "all", logSearchQuery = "";
    private boolean meshCircleEnabled = true;
    private final Set<String> collapsedNodeGroups = new HashSet<>();
    private final Set<String> expandedRuleIds = new HashSet<>();

    private final BroadcastReceiver vpnReceiver = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) { renderUi(); }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        FlxStringsExtra.initCacheDir(new File(getFilesDir(), "i18n"));
        store = new FlxStateStore(this);
        rulesStore = new FlxRulesAuditStore(this);

        FlxFfiBridge.ProbeResult ffi = FlxFfiBridge.probe();
        Log.i(TAG, "flx-ffi probe: nativeLoaded=" + ffi.nativeLoaded + " backend=" + ffi.backend);
        if (rulesStore.getLogs().isEmpty()) {
            rulesStore.appendLog("system", "ffi.probe", ffi.nativeLoaded ? "native" : "builtin");
        }

        localServer = new MeshLocalServer(new File(getFilesDir(), "received"));
        meshController = new FlxMeshController(this, store, localServer, io, main, this::renderUi);
        wave3031Controller = new FlxWave3031Controller(this, store, new FlxWave3031Store(this), io, main, this::renderUi);
        handleIncomingIntent(getIntent());
        FlxStringsExtra.ensurePackAsync(store.getLocaleId(), io, main::post, this::renderUi);
        renderUi();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        cancelPendingSheet();
        FlxSheets.dismissActive();
        setIntent(intent);
        handleIncomingIntent(intent);
        renderUi();
    }

    @Override
    protected void onStart() {
        super.onStart();
        IntentFilter filter = new IntentFilter(FlxVpnService.ACTION_STATE_CHANGED);
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(vpnReceiver, filter, Context.RECEIVER_NOT_EXPORTED);
        else registerReceiver(vpnReceiver, filter);
    }

    @Override protected void onPause() { super.onPause(); cancelPendingSheet(); }
    @Override protected void onStop() { super.onStop(); try { unregisterReceiver(vpnReceiver); } catch (Exception ignored) { } }
    @Override protected void onDestroy() { cancelPendingSheet(); FlxSheets.dismissActive(); if (localServer != null) localServer.stop(); io.shutdownNow(); super.onDestroy(); }

    private void cancelPendingSheet() {
        if (pendingSheetTask != null) { main.removeCallbacks(pendingSheetTask); pendingSheetTask = null; }
    }

    private void handleIncomingIntent(Intent intent) {
        if (intent == null) return;
        String tab = intent.getStringExtra("tab");
        if ("home".equals(tab)) { currentTab = 0; settingsSubPage = ""; }
        else if ("nodes".equals(tab) || "proxy".equals(tab)) { currentTab = 1; proxySubTab = "nodes"; settingsSubPage = ""; }
        else if ("rules".equals(tab)) { currentTab = 1; proxySubTab = "rules"; settingsSubPage = ""; }
        else if ("mesh".equals(tab)) { currentTab = 2; settingsSubPage = ""; }
        else if ("settings".equals(tab)) { currentTab = 4; settingsSubPage = ""; }
        String sub = intent.getStringExtra("settings_sub");
        if (sub != null && !sub.isEmpty()) { currentTab = 4; settingsSubPage = sub; }
        String themeArg = intent.getStringExtra("theme");
        if ("light".equals(themeArg) || "dark".equals(themeArg) || "system".equals(themeArg)) store.setThemeId(themeArg);
        String localeArg = intent.getStringExtra("locale");
        if (localeArg != null && !localeArg.isEmpty()) store.setLocaleId(localeArg);
        String probeArg = intent.getStringExtra("rule_probe");
        if (probeArg != null) ruleProbeQuery = probeArg;
        if ("feedback".equals(tab)) {
            cancelPendingSheet();
            pendingSheetTask = () -> {
                pendingSheetTask = null;
                FlxSheets.showFeedbackModal(this, resolvePalette(), FlxStrings.resolve(store.getLocaleId()), v1State, v1Callbacks());
            };
            main.post(pendingSheetTask);
        }
        if (Intent.ACTION_SEND.equals(intent.getAction())) {
            String shared = intent.getStringExtra(Intent.EXTRA_TEXT);
            if (shared != null && !shared.trim().isEmpty()) {
                if (shared.trim().startsWith("flx://pair?")) { currentTab = 2; meshController.probeAndPair(shared.trim(), ""); }
                else { currentTab = 1; FlxActivityActions.importNodesOrSubscription(this, store, rulesStore, io, main, shared.trim(), this::renderUi); }
            }
        }
    }

    private FlxPalette resolvePalette() { return FlxPalette.resolve(store.getThemeId(), FlxPalette.isSystemDark(this)); }
    private boolean isTabletLayout() { return getResources().getConfiguration().smallestScreenWidthDp >= 600; }

    private void onSelectNavTab(int idx) {
        cancelPendingSheet();
        FlxSheets.dismissActive();
        if (idx == 3) {
            FlxSheets.showFeedbackModal(this, resolvePalette(), FlxStrings.resolve(store.getLocaleId()), v1State, v1Callbacks());
            return;
        }
        if (idx == 4 && currentTab == 4) settingsSubPage = "";
        currentTab = idx;
        renderUi();
    }

    private void renderUi() {
        FlxPalette p = resolvePalette();
        FlxStrings s = FlxStrings.resolve(store.getLocaleId());
        LinearLayout root = new LinearLayout(this);
        root.setBackgroundColor(p.bgCanvas);
        if (isTabletLayout()) {
            root.setOrientation(LinearLayout.HORIZONTAL);
            root.addView(FlxV1Panels.buildTabletSidebar(this, p, s, currentTab, this::onSelectNavTab));
            root.addView(FlxUiKit.vHairline(this, p));
            root.addView(buildMainPane(p, s, true));
        } else {
            root.setOrientation(LinearLayout.VERTICAL);
            root.addView(buildMainPane(p, s, false));
            root.addView(FlxUiKit.hairline(this, p, 0));
            root.addView(FlxV1Panels.buildPhoneBottomNav(this, p, s, currentTab, this::onSelectNavTab));
        }
        setContentView(root);
        FlxPalette.syncSystemBars(this, p);
    }

    private View buildMainPane(FlxPalette p, FlxStrings s, boolean tablet) {
        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setLayoutParams(tablet
            ? new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f)
            : new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));

        boolean hasPeer = !store.getPeerName().isEmpty();
        int totalDevs = hasPeer ? 2 : 1;
        int onlineDevs = meshCircleEnabled ? (hasPeer && "CONNECTED".equals(store.getPeerLifecycleState()) ? 2 : 1) : 0;
        String meshBadge = onlineDevs + "/" + totalDevs + " " + s.t("common.online");

        col.addView(FlxSheets.buildNavHeader(this, p, s, currentTab, proxySubTab, settingsSubPage, meshBadge, headerActions(p, s)));
        col.addView(FlxUiKit.hairline(this, p, 0));

        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        LinearLayout wrap = new LinearLayout(this);
        wrap.setOrientation(LinearLayout.VERTICAL);
        wrap.setPadding(FlxUiKit.dp(this, 14), FlxUiKit.dp(this, 12), FlxUiKit.dp(this, 14), FlxUiKit.dp(this, 20));
        wrap.addView(buildCurrentTab(p, s));
        scroll.addView(wrap);
        col.addView(scroll);
        return col;
    }

    private FlxSheets.HeaderActions headerActions(FlxPalette p, FlxStrings s) {
        return new FlxSheets.HeaderActions() {
            @Override public void onScan() { FlxActivityActions.launchQrScanner(FlxMainActivity.this, s); }
            @Override public void onAddNode() { FlxSheets.showAddNodeSheet(FlxMainActivity.this, p, s, nodeCallbacks(p, s)); }
            @Override public void onAddRule() { FlxSheets.showAddRuleSheet(FlxMainActivity.this, p, s, "", proxyRuleCallbacks(p, s)); }
            @Override public void onPingAll() { FlxActivityActions.pingNodes(store, io, main, FlxMainActivity.this::renderUi); }
            @Override public void onRefreshAll() { Toast.makeText(FlxMainActivity.this, s.t("nodes.refresh_all"), Toast.LENGTH_SHORT).show(); }
            @Override public void onProxyMore() {
                if ("rules".equals(proxySubTab)) onAddRule();
                else FlxSheets.showActionMenu(FlxMainActivity.this, p, s.t("tab.nodes"),
                    new String[]{s.t("nodes.ping_all"), s.t("nodes.refresh_all")},
                    new Runnable[]{this::onPingAll, this::onRefreshAll});
            }
            @Override public void onOpenPairSheet() { FlxSheets.showPairGenerateSheet(FlxMainActivity.this, p, s, localServer, meshCallbacks(p, s)); }
            @Override public void onSelectProxySub(String sub) { proxySubTab = sub; renderUi(); }
            @Override public void onSettingsBack() { FlxSheets.dismissActive(); settingsSubPage = ""; renderUi(); }
            @Override public void onRefreshPermissions() { renderUi(); Toast.makeText(FlxMainActivity.this, s.t("set.perm_refresh"), Toast.LENGTH_SHORT).show(); }
            @Override public void onExportLogs() { FlxActivityActions.exportLogs(FlxMainActivity.this, rulesStore, s); }
        };
    }

    private View buildCurrentTab(FlxPalette p, FlxStrings s) {
        if (currentTab == 0) {
            return HomeTabView.build(this, p, s, store, rulesStore, wave3031Controller.getStore().getCircles(),
                meshCircleEnabled, new HomeTabView.Callbacks() {
                    @Override public void onToggleVpn() { FlxActivityActions.toggleVpn(FlxMainActivity.this, store); }
                    @Override public void onOpenModeSheet() { FlxSheets.showModeSheet(FlxMainActivity.this, p, s, store, rulesStore, FlxMainActivity.this::renderUi); }
                    @Override public void onOpenScopeSheet() { FlxSheets.showExitNodeSheet(FlxMainActivity.this, p, s, store, "home.cell_scope", FlxMainActivity.this::renderUi); }
                    @Override public void onOpenStrategySheet() { FlxSheets.showStrategySheet(FlxMainActivity.this, p, s, store, FlxMainActivity.this::renderUi); }
                    @Override public void onOpenExitSheet() { FlxSheets.showExitNodeSheet(FlxMainActivity.this, p, s, store, "home.cell_exit", FlxMainActivity.this::renderUi); }
                    @Override public void onPingAll() { FlxActivityActions.pingNodes(store, io, main, FlxMainActivity.this::renderUi); }
                    @Override public void onOpenProxyTab() { currentTab = 1; renderUi(); }
                    @Override public void onOpenMeshTab() { currentTab = 2; renderUi(); }
                    @Override public void onToggleCircleEnabled() { meshCircleEnabled = !meshCircleEnabled; renderUi(); }
                    @Override public void onTogglePeerConnected() { togglePeerLifecycle(); }
                    @Override public void onOpenPairSheet() { FlxSheets.showPairGenerateSheet(FlxMainActivity.this, p, s, localServer, meshCallbacks(p, s)); }
                });
        }
        if (currentTab == 1) {
            return "rules".equals(proxySubTab)
                ? ProxyRulesView.build(this, p, s, store, rulesStore, FlxVpnService.getRoutingEngine(),
                    ruleProbeQuery, ruleActionFilter, expandedRuleIds, proxyRuleCallbacks(p, s))
                : NodesTabView.build(this, p, s, store, nodeSearchQuery, nodeGroupFilter, nodeSortMode,
                    collapsedNodeGroups, nodeCallbacks(p, s));
        }
        if (currentTab == 2) {
            return MeshTabView.build(this, p, s, store, meshSearchQuery, meshStatusFilter, meshCircleEnabled, meshCallbacks(p, s));
        }
        return SettingsTabView.build(this, p, s, store, rulesStore, settingsSubPage, logActorFilter, logSearchQuery,
            v1State, v1Callbacks(), settingsCallbacks(p, s));
    }

    private NodesTabView.Callbacks nodeCallbacks(FlxPalette p, FlxStrings s) {
        return new NodesTabView.Callbacks() {
            @Override public void onSearchChanged(String q) { nodeSearchQuery = q; renderUi(); }
            @Override public void onFilterChanged(String f) { nodeGroupFilter = f; renderUi(); }
            @Override public void onSortChanged(String m) { nodeSortMode = m; renderUi(); }
            @Override public void onToggleGroupExpand(String g) { if (!collapsedNodeGroups.remove(g)) collapsedNodeGroups.add(g); renderUi(); }
            @Override public void onOpenAddSheet() { FlxSheets.showAddNodeSheet(FlxMainActivity.this, p, s, this); }
            @Override public void onImportInput(String raw) { FlxActivityActions.importNodesOrSubscription(FlxMainActivity.this, store, rulesStore, io, main, raw, FlxMainActivity.this::renderUi); }
            @Override public void onScanQr() { FlxActivityActions.launchQrScanner(FlxMainActivity.this, s); }
            @Override public void onPingAll() { FlxActivityActions.pingNodes(store, io, main, FlxMainActivity.this::renderUi); }
            @Override public void onRefreshSub(String g) { Toast.makeText(FlxMainActivity.this, s.t("nodes.refresh_all"), Toast.LENGTH_SHORT).show(); }
            @Override public void onOpenSubMenu(String g) {
                FlxSheets.showActionMenu(FlxMainActivity.this, p, "Default".equals(g) ? s.t("nodes.default_sub") : g,
                    new String[]{s.t("nodes.ping_all"), s.t("nodes.refresh_all"), s.t("common.delete")},
                    new Runnable[]{this::onPingAll, () -> {}, () -> { store.removeGroup(g); renderUi(); }});
            }
            @Override public void onOpenNodeMenu(FlxNode n) {
                FlxSheets.showActionMenu(FlxMainActivity.this, p, n.name,
                    new String[]{s.t("nodes.set_exit"), s.t("nodes.remove")},
                    new Runnable[]{() -> onSelectNode(n.id), () -> onRemoveNode(n.id)});
            }
            @Override public void onSelectNode(String id) { store.setSelectedNodeId(id); store.setAutoSelectExit(false); rulesStore.appendLog("me", "node.select", id); renderUi(); }
            @Override public void onRemoveNode(String id) { store.removeNode(id); rulesStore.appendLog("me", "node.remove", id); renderUi(); }
        };
    }

    private ProxyRulesView.Callbacks proxyRuleCallbacks(FlxPalette p, FlxStrings s) {
        return new ProxyRulesView.Callbacks() {
            @Override public void onProbeDomainChanged(String q) { ruleProbeQuery = q; renderUi(); }
            @Override public void onActionFilterChanged(String f) { ruleActionFilter = f; renderUi(); }
            @Override public void onToggleRuleExpand(String id) { if (!expandedRuleIds.remove(id)) expandedRuleIds.add(id); renderUi(); }
            @Override public void onOpenAddRuleSheet() { FlxSheets.showAddRuleSheet(FlxMainActivity.this, p, s, "", this); }
            @Override public void onOpenAddRuleWithDomain(String d) { FlxSheets.showAddRuleSheet(FlxMainActivity.this, p, s, d, this); }
            @Override public void onOpenRuleMenu(UserRule r) { FlxSheets.showRuleMenu(FlxMainActivity.this, p, s, r, this); }
            @Override public void onOpenFallbackMenu() { FlxSheets.showFallbackActionSheet(FlxMainActivity.this, p, s, rulesStore, FlxMainActivity.this::renderUi); }
            @Override public void onOpenRuleDbSheet() { Toast.makeText(FlxMainActivity.this, s.t("rules.geo_footer"), Toast.LENGTH_SHORT).show(); }
            @Override public void onAddRule(String mt, String val, String out) { rulesStore.addRule(mt, val, out); renderUi(); }
            @Override public void onToggleRule(String id) { rulesStore.toggleRule(id); renderUi(); }
            @Override public void onDeleteRule(String id) { rulesStore.deleteRule(id); renderUi(); }
        };
    }

    private MeshTabView.Callbacks meshCallbacks(FlxPalette p, FlxStrings s) {
        return new MeshTabView.Callbacks() {
            @Override public void onSearchChanged(String q) { meshSearchQuery = q; renderUi(); }
            @Override public void onStatusFilterChanged(String f) { meshStatusFilter = f; renderUi(); }
            @Override public void onToggleCircleEnabled() { meshCircleEnabled = !meshCircleEnabled; renderUi(); }
            @Override public void onTogglePeerConnected() { togglePeerLifecycle(); }
            @Override public void onOpenPairGenerateSheet() { FlxSheets.showPairGenerateSheet(FlxMainActivity.this, p, s, localServer, this); }
            @Override public void onOpenPairInputSheet() { FlxSheets.showPairInputSheet(FlxMainActivity.this, p, s, this); }
            @Override public void onProbeAndPair(String in, String pin) { meshController.probeAndPair(in, pin); }
            @Override public void onGenerateLocalPair() { meshController.startLocalPairingServer(); }
            @Override public void onCopyLocalPair(String t) { meshController.copyToClipboard(t); }
        };
    }

    private SettingsTabView.Callbacks settingsCallbacks(FlxPalette p, FlxStrings s) {
        return new SettingsTabView.Callbacks() {
            @Override public void onOpenSubPage(String sub) { FlxSheets.dismissActive(); settingsSubPage = sub; renderUi(); }
            @Override public void onSelectLocale(String loc) {
                store.setLocaleId(loc);
                rulesStore.appendLog("me", "locale.set", loc);
                boolean loading = FlxStringsExtra.ensurePackAsync(loc, io, main::post, () -> {
                    FlxSheets.dismissActive();
                    renderUi();
                });
                if (!loading) {
                    FlxSheets.dismissActive();
                    renderUi();
                } else {
                    FlxSheets.showLanguageSheet(FlxMainActivity.this, resolvePalette(), FlxStrings.resolve(store.getLocaleId()), store, this);
                }
            }
            @Override public void onOpenLanguageSheet() { FlxSheets.showLanguageSheet(FlxMainActivity.this, p, s, store, this); }
            @Override public void onOpenDnsSheet() { FlxSheets.showDnsSheet(FlxMainActivity.this, p, s, store, FlxMainActivity.this::renderUi); }
            @Override public void onSelectTheme(String th) { store.setThemeId(th); rulesStore.appendLog("me", "theme.set", th); renderUi(); }
            @Override public void onOpenFeedback() { FlxSheets.showFeedbackModal(FlxMainActivity.this, p, s, v1State, v1Callbacks()); }
            @Override public void onLogFilterChanged(String f) { logActorFilter = f; renderUi(); }
            @Override public void onLogSearchChanged(String q) { logSearchQuery = q; renderUi(); }
            @Override public void onExportLogs() { FlxActivityActions.exportLogs(FlxMainActivity.this, rulesStore, s); }
            @Override public void onRefreshPermissions() { renderUi(); }
            @Override public void onOpenPermissionGrant(String permKey) { FlxActivityActions.handlePermissionGrant(FlxMainActivity.this, permKey, FlxMainActivity.this::renderUi); }
            @Override public void onStateChanged() { renderUi(); }
        };
    }

    private FlxV1Panels.V1Callbacks v1Callbacks() {
        return new FlxV1Panels.V1Callbacks() {
            @Override public void onExportBackupSaf() { FlxActivityActions.launchSaf(FlxMainActivity.this, FlxStrings.resolve(store.getLocaleId()), Intent.ACTION_CREATE_DOCUMENT, FlxV1Models.BACKUP_MIME_TYPE, "flx-backup." + FlxV1Models.BACKUP_EXTENSION, FlxActivityActions.REQ_SAF_EXPORT); }
            @Override public void onImportBackupSaf() { FlxActivityActions.launchSaf(FlxMainActivity.this, FlxStrings.resolve(store.getLocaleId()), Intent.ACTION_OPEN_DOCUMENT, "*/*", null, FlxActivityActions.REQ_SAF_IMPORT); }
            @Override public void onResetPreferences() {
                store.setRoutingMode("rule"); store.setThemeId("system"); store.setDnsMode("auto");
                store.setMixedPort("7890"); store.setAllowLanShare(false); store.setFallbackRelay("");
                renderUi();
            }
            @Override public void onStateChanged() { renderUi(); }
        };
    }

    private void togglePeerLifecycle() {
        if ("CONNECTED".equals(store.getPeerLifecycleState())) meshController.disconnectPeerKeepRecord();
        else meshController.reconnectSavedPeer();
    }

    @Override
    protected void onActivityResult(int req, int res, Intent data) {
        super.onActivityResult(req, res, data);
        if (req == FlxActivityActions.REQ_VPN_PREPARE && res == RESULT_OK) FlxActivityActions.startVpnService(this, store);
        else if (req == FlxActivityActions.REQ_SCAN_QR && res == RESULT_OK && data != null) {
            String scanned = data.getStringExtra("SCAN_RESULT");
            if (scanned != null && !scanned.trim().isEmpty()) FlxActivityActions.importNodesOrSubscription(this, store, rulesStore, io, main, scanned.trim(), this::renderUi);
        } else if (req == FlxActivityActions.REQ_SAF_EXPORT && res == RESULT_OK && data != null && data.getData() != null) {
            v1State.lastBackupStatus = FlxV1Models.buildBackupExportRpc(data.getData().toString());
            renderUi();
        } else if (req == FlxActivityActions.REQ_SAF_IMPORT && res == RESULT_OK && data != null && data.getData() != null) {
            v1State.lastBackupStatus = FlxV1Models.buildBackupImportRpc(data.getData().toString());
            renderUi();
        }
    }
}
