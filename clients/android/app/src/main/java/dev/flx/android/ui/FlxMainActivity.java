// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.MotionEvent;
import android.view.View;
import android.window.OnBackInvokedDispatcher;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.model.FlxWave3031Store;
import dev.flx.android.ui.FlxOpenAccessCatalog.OpenAccessState;
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;
import dev.flx.android.vpn.FlxVpnService;
import java.io.File;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Pixel-faithful confirmed `flx-design.html` Mobile Activity (`dev.flx.android`). */
public final class FlxMainActivity extends Activity {
    private static final String TAG = "flx";

    private FlxStateStore store;
    private FlxRulesAuditStore rulesStore;
    private MeshLocalServer localServer;
    private FlxMeshController meshController;
    private FlxWave3031Controller wave3031Controller;
    private final V1RuntimeState v1State = new V1RuntimeState();
    private final OpenAccessState openAccessState = new OpenAccessState();
    private final ExecutorService io = Executors.newCachedThreadPool();
    private final Handler main = new Handler(Looper.getMainLooper());
    private final FlxTrafficMeter trafficMeter = new FlxTrafficMeter(main);
    private FlxEdgeSwipeBack swipeBack;
    private FlxNavTransitionHost activeSubNavHost;
    private boolean pendingPushAnim = false;
    private Runnable pendingSheetTask;

    private int currentTab = 0; // 0=home, 1=proxy, 2=mesh, 4=settings (Feedback via floating bubble + modal)
    private String proxySubTab = "nodes";
    private String settingsSubPage = "";
    private final int[] feedbackFabTranslationPx = {0, 0};
    private boolean reopenFeedbackAfterImagePick = false;
    private String nodeSearchQuery = "", nodeGroupFilter = "all", nodeSortMode = "default";
    private String ruleProbeQuery = "", ruleActionFilter = "all", ruleProbeTarget = "";
    private boolean ruleProbeBarOpen = false;
    private String meshSearchQuery = "", meshStatusFilter = "all", meshCircleFilter = "all";
    private String logActorFilter = "all", logSearchQuery = "";
    private boolean meshCircleEnabled = true, tabletSidebarCollapsed = false;
    private String homeViewMode = "overview";
    private int tabletSidebarWidthDp = FlxResponsiveLayout.SIDEBAR_DEFAULT_DP;
    private FlxResponsiveLayout.Tier activeTier = FlxResponsiveLayout.Tier.COMPACT;
    private final Set<String> collapsedNodeGroups = new HashSet<>(), expandedRuleIds = new HashSet<>(), expandedCapGroups = new HashSet<>();
    private final Set<Integer> expandedLogIndices = new HashSet<>(), undoneLogIndices = new HashSet<>();
    private final BroadcastReceiver vpnReceiver = new BroadcastReceiver() { @Override public void onReceive(Context c, Intent i) { renderUi(); } };

    @Override protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        FlxStringsExtra.initCacheDir(new File(getFilesDir(), "i18n"));
        store = new FlxStateStore(this); rulesStore = new FlxRulesAuditStore(this);
        v1State.openAccessHttpEnabled = true; v1State.openAccessTimeoutSec = 15;
        if (!v1State.openAccessLanCircles.contains("default")) v1State.openAccessLanCircles.add("default");
        FlxFfiBridge.ProbeResult ffi = FlxFfiBridge.probe();
        Log.i(TAG, "flx-ffi probe: nativeLoaded=" + ffi.nativeLoaded + " backend=" + ffi.backend);
        if (rulesStore.getLogs().isEmpty()) rulesStore.appendLog("system", "ffi.probe", ffi.nativeLoaded ? "native" : "builtin");

        localServer = new MeshLocalServer(new File(getFilesDir(), "received"));
        meshController = new FlxMeshController(this, store, localServer, io, main, this::renderUi);
        wave3031Controller = new FlxWave3031Controller(this, store, new FlxWave3031Store(this), io, main, this::renderUi);
        swipeBack = new FlxEdgeSwipeBack(this);
        if (Build.VERSION.SDK_INT >= 33) getOnBackInvokedDispatcher().registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::handleBackOrFinish);
        handleIncomingIntent(getIntent());
        FlxStringsExtra.ensurePackAsync(store.getLocaleId(), io, main::post, this::renderUi);
        renderUi();
    }

    @Override public boolean dispatchTouchEvent(MotionEvent ev) {
        boolean can = !settingsSubPage.isEmpty() && !FlxSheets.isShowing();
        if (swipeBack != null && swipeBack.dispatchActivityTouch(ev, getResources().getDisplayMetrics().widthPixels, can, activeSubNavHost, () -> { settingsSubPage = ""; renderUi(); }, super::dispatchTouchEvent)) return true;
        return super.dispatchTouchEvent(ev);
    }
    @SuppressWarnings("deprecation") @Override public void onBackPressed() { if (!handleInAppBack()) super.onBackPressed(); }
    private void handleBackOrFinish() { if (!handleInAppBack()) finish(); }
    private boolean handleInAppBack() {
        if (FlxSheets.isShowing()) { FlxSheets.dismissActive(); return true; }
        if (!settingsSubPage.isEmpty()) { popSettingsSubPageAnimated(); return true; }
        if (currentTab != 0) { currentTab = 0; renderUi(); return true; }
        return false;
    }
    private void openSettingsSubPage(String sub) { FlxSheets.dismissActive(); settingsSubPage = sub; pendingPushAnim = true; renderUi(); }
    private void popSettingsSubPageAnimated() { FlxSheets.dismissActive(); if (activeSubNavHost != null && !settingsSubPage.isEmpty()) activeSubNavHost.animatePop(() -> { settingsSubPage = ""; renderUi(); }); else { settingsSubPage = ""; renderUi(); } }
    @Override public void onConfigurationChanged(Configuration newConfig) { super.onConfigurationChanged(newConfig); FlxSheets.dismissActive(); renderUi(); if (getWindow() != null && getWindow().getDecorView() != null) getWindow().getDecorView().requestApplyInsets(); }
    @Override protected void onNewIntent(Intent intent) { super.onNewIntent(intent); cancelPendingSheet(); FlxSheets.dismissActive(); setIntent(intent); handleIncomingIntent(intent); renderUi(); }
    @Override protected void onStart() { super.onStart(); IntentFilter f = new IntentFilter(FlxVpnService.ACTION_STATE_CHANGED); if (Build.VERSION.SDK_INT >= 33) registerReceiver(vpnReceiver, f, Context.RECEIVER_NOT_EXPORTED); else registerReceiver(vpnReceiver, f); }
    @Override protected void onResume() { super.onResume(); trafficMeter.onResume(); if ("permissions".equals(settingsSubPage)) renderUi(); }
    @Override protected void onPause() { super.onPause(); trafficMeter.onPause(); cancelPendingSheet(); }
    @Override protected void onStop() { super.onStop(); try { unregisterReceiver(vpnReceiver); } catch (Exception ignored) { } }
    @Override protected void onDestroy() { trafficMeter.detach(); cancelPendingSheet(); FlxSheets.bindFabView(null); FlxSheets.dismissActive(); if (localServer != null) localServer.stop(); io.shutdownNow(); super.onDestroy(); }
    private void cancelPendingSheet() { if (pendingSheetTask != null) { main.removeCallbacks(pendingSheetTask); pendingSheetTask = null; } }
    private void handleIncomingIntent(Intent intent) {
        if (intent == null) return;
        String tab = intent.getStringExtra("tab");
        if ("home".equals(tab)) { currentTab = 0; settingsSubPage = ""; }
        else if ("nodes".equals(tab) || "proxy".equals(tab)) { currentTab = 1; proxySubTab = "nodes"; settingsSubPage = ""; }
        else if ("rules".equals(tab)) { currentTab = 1; proxySubTab = "rules"; settingsSubPage = ""; }
        else if ("mesh".equals(tab)) { currentTab = 2; settingsSubPage = ""; }
        else if ("settings".equals(tab)) { currentTab = 4; settingsSubPage = ""; }
        else if ("feedback".equals(tab)) postDebugSheet("feedback");
        String sub = intent.getStringExtra("settings_sub"); if (sub != null && !sub.isEmpty()) { currentTab = 4; settingsSubPage = sub; }
        String oaTab = intent.getStringExtra("open_access_tab"); if ("connect".equals(oaTab) || "caps".equals(oaTab) || "perms".equals(oaTab)) openAccessState.activeTab = oaTab;
        String th = intent.getStringExtra("theme"); if ("light".equals(th) || "dark".equals(th) || "system".equals(th)) store.setThemeId(th);
        String loc = intent.getStringExtra("locale"); if (loc != null && !loc.isEmpty()) store.setLocaleId(loc);
        String pr = intent.getStringExtra("rule_probe"); if (pr != null) ruleProbeQuery = pr;
        String sh = intent.getStringExtra("sheet"); if (sh != null && !sh.isEmpty()) postDebugSheet(sh);
        if (Intent.ACTION_SEND.equals(intent.getAction())) { String t = intent.getStringExtra(Intent.EXTRA_TEXT); if (t != null && !t.trim().isEmpty()) handleScannedOrSharedPayload(t.trim(), "any"); }
    }
    private void postDebugSheet(String sheet) { cancelPendingSheet(); pendingSheetTask = () -> { pendingSheetTask = null; openDebugSheet(sheet); }; main.postDelayed(pendingSheetTask, 220); }
    private void openDebugSheet(String sheet) {
        FlxPalette p = resolvePalette(); FlxStrings s = FlxStrings.resolve(store.getLocaleId());
        View root = getWindow() != null ? getWindow().getDecorView() : null;
        if ("homePlus".equals(sheet)) { View a = root != null ? root.findViewWithTag("flx_home_plus") : null; if (a != null) headerActions(p, s).onOpenHomePlusMenu(a); }
        else if ("mode".equals(sheet)) { View a = findByDesc(root, "flx_home_mode"); if (a != null) FlxHomePopovers.showModePopover(a, this, p, s, store, rulesStore, v1State, this::renderUi); }
        else if ("exit".equals(sheet)) { View a = findByDesc(root, "flx_home_scope"); if (a != null) FlxHomePopovers.showExitPopover(a, this, p, s, store, () -> FlxActivityActions.pingNodes(store, io, main, this::renderUi), this::renderUi); }
        else if ("strategy".equals(sheet)) { View a = findByDesc(root, "flx_home_strat"); if (a != null) FlxHomePopovers.showStrategyPopover(a, this, p, s, store, this::renderUi); }
        else if ("proxyFilter".equals(sheet)) { View a = findByDesc(root, "flx_filter_left"); if (a != null) a.performClick(); }
        else if ("proxySort".equals(sheet)) { View a = findByDesc(root, "flx_filter_right"); if (a != null) a.performClick(); }
        else if ("addSub".equals(sheet)) FlxSheets.showAddNodeSheet(this, p, s, nodeCallbacks(p, s));
        else if ("pairGen".equals(sheet) || "pairShare".equals(sheet)) FlxSheets.showPairSheet(this, p, s, localServer, "share", "", meshCallbacks(p, s));
        else if ("pairIn".equals(sheet) || "pairAdd".equals(sheet)) FlxSheets.showPairSheet(this, p, s, localServer, "join", "", meshCallbacks(p, s));
        else if ("toastTest".equals(sheet)) FlxToast.show(this, s.t("mesh.pair_link_copied"));
        else if ("deviceEdit".equals(sheet)) FlxDeviceEditSheet.show(this, p, s, store, rulesStore, v1State, wave3031Controller.getStore().getCircles(), true, false, this::renderUi);
        else if ("ruleDb".equals(sheet)) FlxSheets.showRuleDbSheet(this, p, s, v1State, this::renderUi);
        else if ("lang".equals(sheet)) FlxSheets.showLanguageSheet(this, p, s, store, settingsCallbacks(p, s));
        else if ("feedback".equals(sheet)) FlxSheets.showFeedbackModal(this, p, s, store, v1State, v1Callbacks());
    }
    private static View findByDesc(View root, String desc) { if (root == null) return null; java.util.ArrayList<View> h = new java.util.ArrayList<>(); root.findViewsWithText(h, desc, View.FIND_VIEWS_WITH_CONTENT_DESCRIPTION); return h.isEmpty() ? null : h.get(0); }
    private FlxPalette resolvePalette() { return FlxPalette.resolve(store.getThemeId(), FlxPalette.isSystemDark(this)); }
    private FlxResponsiveLayout.Tier currentTier() { return FlxResponsiveLayout.resolveTier(this); }
    private void onSelectNavTab(int idx) { cancelPendingSheet(); FlxSheets.dismissActive(); if (idx == 4) { if (FlxResponsiveLayout.usesSidebar(currentTier())) { if (settingsSubPage.isEmpty()) settingsSubPage = "general"; } else if (currentTab == 4) settingsSubPage = ""; } currentTab = idx; renderUi(); }
    private void openFeedbackModal() { FlxSheets.showFeedbackModal(this, resolvePalette(), FlxStrings.resolve(store.getLocaleId()), store, v1State, v1Callbacks()); }
    private void renderUi() {
        FlxPalette p = resolvePalette(); FlxStrings s = FlxStrings.resolve(store.getLocaleId());
        FlxResponsiveLayout.Tier tier = currentTier(); activeTier = tier;
        int dir = s.isRtl() ? View.LAYOUT_DIRECTION_RTL : View.LAYOUT_DIRECTION_LTR;
        if (getWindow() != null && getWindow().getDecorView() != null) getWindow().getDecorView().setLayoutDirection(dir);
        if (FlxResponsiveLayout.usesSidebar(tier)) {
            if (currentTab == 4 && settingsSubPage.isEmpty()) settingsSubPage = "general";
            int sbW = FlxResponsiveLayout.sidebarWidthDp(tier, tabletSidebarCollapsed, tabletSidebarWidthDp);
            View sb = currentTab == 4 ? FlxResponsiveLayout.buildTabletSettingsSidebar(this, p, s, settingsSubPage, sbW, () -> { currentTab = 0; settingsSubPage = ""; renderUi(); }, sub -> { settingsSubPage = sub; renderUi(); })
                : FlxV1Panels.buildTabletSidebar(this, p, s, currentTab, tabletSidebarCollapsed, sbW, store.getThemeId(), this::onSelectNavTab, this::openFeedbackModal, () -> { tabletSidebarCollapsed = !tabletSidebarCollapsed; renderUi(); }, th -> { store.setThemeId(th); rulesStore.appendLog("me", "theme.set", th); renderUi(); });
            View div = (FlxResponsiveLayout.isExpanded(tier) && !tabletSidebarCollapsed && currentTab != 4) ? FlxResponsiveLayout.buildSidebarResizer(this, p, sbW, nw -> { tabletSidebarWidthDp = nw; renderUi(); }) : FlxUiKit.vHairline(this, p);
            FlxSheets.bindFabView(null); setContentView(FlxResponsiveLayout.buildAdaptiveSidebarShell(this, p, dir, sb, div, buildMainPane(p, s, tier), tier, main, this::renderUi));
        } else {
            View mainPane = buildMainPane(p, s, tier), botNav = FlxV1Panels.buildPhoneBottomNav(this, p, s, currentTab, this::onSelectNavTab), fab = FlxV1Panels.buildDraggableFeedbackFab(this, p, s, feedbackFabTranslationPx, this::openFeedbackModal);
            FlxSheets.bindFabView(fab); setContentView(FlxResponsiveLayout.buildAdaptivePhoneShell(this, p, dir, mainPane, botNav, fab, tier, main, this::renderUi));
        }
        FlxPalette.syncSystemBars(this, p);
    }

    private View buildMainPane(FlxPalette p, FlxStrings s, FlxResponsiveLayout.Tier tier) {
        boolean tablet = FlxResponsiveLayout.usesSidebar(tier);
        LinearLayout.LayoutParams lp = tablet ? new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f)
            : new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f);
        if (!tablet && currentTab == 4 && !settingsSubPage.isEmpty()) {
            FlxNavTransitionHost host = new FlxNavTransitionHost(this, buildSinglePane(p, s, "", tier), buildSinglePane(p, s, settingsSubPage, tier), p.bgCanvas);
            host.setLayoutParams(lp); activeSubNavHost = host;
            if (pendingPushAnim) { pendingPushAnim = false; host.animatePush(); }
            return host;
        }
        activeSubNavHost = null; pendingPushAnim = false;
        View pane = buildSinglePane(p, s, settingsSubPage, tier); pane.setLayoutParams(lp); return pane;
    }

    private View buildSinglePane(FlxPalette p, FlxStrings s, String subPage, FlxResponsiveLayout.Tier tier) {
        LinearLayout col = new LinearLayout(this); col.setOrientation(LinearLayout.VERTICAL);
        boolean hasPeer = !store.getPeerName().isEmpty(), tablet = FlxResponsiveLayout.usesSidebar(tier);
        int totalDevs = hasPeer ? 2 : 1, onlineDevs = meshCircleEnabled ? (hasPeer && "CONNECTED".equals(store.getPeerLifecycleState()) ? 2 : 1) : 0;
        col.addView(FlxNavHeader.build(this, p, s, currentTab, proxySubTab, subPage, openAccessState.activeTab,
            logActorFilter, logSearchQuery, onlineDevs + "/" + totalDevs + " " + s.t("common.online"), tablet, headerActions(p, s)));
        col.addView(FlxUiKit.hairline(this, p, 0));
        ScrollView scroll = new ScrollView(this); scroll.setFillViewport(true);
        scroll.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        boolean isSceneZero = currentTab == 0 && store.getNodes().isEmpty() && store.getPeerName().isEmpty();
        scroll.addView(FlxResponsiveLayout.buildStageWrap(this, tier, isSceneZero, buildCurrentTab(p, s, subPage, tier)));
        col.addView(scroll); return col;
    }
    private FlxSheets.HeaderActions headerActions(FlxPalette p, FlxStrings s) {
        return new FlxSheets.HeaderActions() {
            @Override public void onScan(String mode) { FlxActivityActions.launchQrScanner(FlxMainActivity.this, mode); }
            @Override public void onOpenHomePlusMenu(View anchor) { FlxHomePopovers.showHomePlusMenu(anchor, FlxMainActivity.this, p, s, () -> onScan("any"), this::onAddNode, this::onOpenPairSheet); }
            @Override public void onAddNode() { FlxSheets.showAddNodeSheet(FlxMainActivity.this, p, s, nodeCallbacks(p, s)); }
            @Override public void onAddRule() { FlxSheets.showAddRuleSheet(FlxMainActivity.this, p, s, store, v1State, "", proxyRuleCallbacks(p, s)); }
            @Override public void onPingAll() { FlxActivityActions.pingNodes(store, io, main, FlxMainActivity.this::renderUi); }
            @Override public void onRefreshAll() { FlxActivityActions.refreshSubscriptionGroup(FlxMainActivity.this, store, rulesStore, v1State, s, null, io, main, FlxMainActivity.this::renderUi); }
            @Override public void onProxyMore(View a) { FlxDropdownPopup.showActions(a, p, new String[]{s.t("nodes.ping_all"), s.t("nodes.refresh_all")}, new boolean[]{false, false}, new Runnable[]{this::onPingAll, this::onRefreshAll}); }
            @Override public void onToggleRuleProbe() { ruleProbeBarOpen = !ruleProbeBarOpen; if (!ruleProbeBarOpen) ruleProbeTarget = ""; renderUi(); }
            @Override public void onRulesGlobalMore(View a) {
                boolean allExp = !rulesStore.getRules().isEmpty() && expandedRuleIds.size() >= rulesStore.getRules().size();
                FlxSheets.showRulesGlobalMoreSheet(a, p, s, ruleProbeBarOpen, allExp, this::onToggleRuleProbe,
                    () -> { if (allExp) expandedRuleIds.clear(); else for (UserRule r : rulesStore.getRules()) expandedRuleIds.add(r.id); renderUi(); },
                    () -> { String cp = s.t("rules.copy_prefix") + (v1State.customRuleGroups.size() + 1); v1State.customRuleGroups.add(cp); store.setRuleGroupId(cp); renderUi(); },
                    () -> { rulesStore.clearAllRules(); expandedRuleIds.clear(); renderUi(); });
            }
            @Override public void onOpenPairSheet() { FlxSheets.showPairSheet(FlxMainActivity.this, p, s, localServer, "join", "", meshCallbacks(p, s)); }
            @Override public void onSelectProxySub(String sub) { proxySubTab = sub; renderUi(); }
            @Override public void onSettingsBack() { popSettingsSubPageAnimated(); }
            @Override public void onRefreshPermissions() { renderUi(); FlxToast.show(FlxMainActivity.this, s.t("set.perm_refresh")); }
            @Override public void onExportLogs() { FlxActivityActions.exportLogs(FlxMainActivity.this, rulesStore, s); }
            @Override public void onLogsMore(View a) { FlxDropdownPopup.showActions(a, p, new String[]{s.t("set.logs_export_diag"), s.t("set.logs_clear")}, new boolean[]{false, true}, new Runnable[]{() -> FlxActivityActions.exportLogs(FlxMainActivity.this, rulesStore, s), () -> { rulesStore.clearLogs(); renderUi(); }}); }
            @Override public void onOpenAiLogs() { logActorFilter = "ai"; openSettingsSubPage("logs"); }
            @Override public void onSelectOpenAccessTab(String tab) { openAccessState.activeTab = tab; renderUi(); }
            @Override public void onLogFilterSelect(String f) { logActorFilter = f; renderUi(); }
            @Override public void onLogSearchChanged(String q) { logSearchQuery = q; renderUi(); }
        };
    }

    private View buildCurrentTab(FlxPalette p, FlxStrings s, String subPage, FlxResponsiveLayout.Tier tier) {
        if (currentTab != 0) trafficMeter.bindView(null, false);
        if (currentTab == 0) {
            return HomeTabView.build(this, p, s, store, rulesStore, wave3031Controller.getStore().getCircles(),
                meshCircleEnabled, tier, homeViewMode, trafficMeter, new HomeTabView.Callbacks() {
                    @Override public void onToggleVpn() { FlxActivityActions.toggleVpn(FlxMainActivity.this, store); }
                    @Override public void onOpenModePopover(View a) { FlxHomePopovers.showModePopover(a, FlxMainActivity.this, p, s, store, rulesStore, v1State, FlxMainActivity.this::renderUi); }
                    @Override public void onOpenScopePopover(View a) { FlxHomePopovers.showExitPopover(a, FlxMainActivity.this, p, s, store, () -> FlxActivityActions.pingNodes(store, io, main, FlxMainActivity.this::renderUi), FlxMainActivity.this::renderUi); }
                    @Override public void onOpenStrategyPopover(View a) { FlxHomePopovers.showStrategyPopover(a, FlxMainActivity.this, p, s, store, FlxMainActivity.this::renderUi); }
                    @Override public void onOpenExitPopover(View a) { FlxHomePopovers.showExitPopover(a, FlxMainActivity.this, p, s, store, () -> FlxActivityActions.pingNodes(store, io, main, FlxMainActivity.this::renderUi), FlxMainActivity.this::renderUi); }
                    @Override public void onPingAll() { FlxActivityActions.pingNodes(store, io, main, FlxMainActivity.this::renderUi); }
                    @Override public void onOpenProxyTab() { currentTab = 1; renderUi(); }
                    @Override public void onOpenMeshTab() { currentTab = 2; renderUi(); }
                    @Override public void onToggleCircleEnabled() { meshCircleEnabled = !meshCircleEnabled; renderUi(); }
                    @Override public void onTogglePeerConnected() { togglePeerLifecycle(); }
                    @Override public void onOpenPairSheet() { FlxSheets.showPairSheet(FlxMainActivity.this, p, s, localServer, "join", "", meshCallbacks(p, s)); }
                    @Override public void onOpenPairShareSheet() { FlxSheets.showPairSheet(FlxMainActivity.this, p, s, localServer, "share", "", meshCallbacks(p, s)); }
                    @Override public void onSelectHomeViewMode(String m) { homeViewMode = m; renderUi(); }
                });
        }
        if (currentTab == 1) return "rules".equals(proxySubTab)
            ? ProxyRulesView.build(this, p, s, store, rulesStore, FlxVpnService.getRoutingEngine(), v1State, ruleProbeQuery, ruleActionFilter, ruleProbeBarOpen, ruleProbeTarget, expandedRuleIds, proxyRuleCallbacks(p, s))
            : NodesTabView.build(this, p, s, store, v1State, nodeSearchQuery, nodeGroupFilter, nodeSortMode, collapsedNodeGroups, nodeCallbacks(p, s));
        if (currentTab == 2) return MeshTabView.build(this, p, s, store, v1State, wave3031Controller.getStore().getCircles(), meshCircleFilter, meshSearchQuery, meshStatusFilter, meshCircleEnabled, meshCallbacks(p, s));
        return SettingsTabView.build(this, p, s, store, rulesStore, subPage, logActorFilter, logSearchQuery,
            expandedLogIndices, undoneLogIndices, v1State, openAccessState, expandedCapGroups,
            new FlxOpenAccessView.Callbacks() {
                @Override public void onStateChanged() { renderUi(); }
                @Override public void onJumpToAiLogs(String q) { logActorFilter = "ai"; logSearchQuery = q; openSettingsSubPage("logs"); }
            }, v1Callbacks(), settingsCallbacks(p, s));
    }

    private NodesTabView.Callbacks nodeCallbacks(FlxPalette p, FlxStrings s) {
        return new NodesTabView.Callbacks() {
            @Override public void onSearchChanged(String q) { nodeSearchQuery = q; renderUi(); }
            @Override public void onFilterChanged(String f) { nodeGroupFilter = f; renderUi(); }
            @Override public void onSortChanged(String m) { nodeSortMode = m; renderUi(); }
            @Override public void onToggleGroupExpand(String g) { if (!collapsedNodeGroups.remove(g)) collapsedNodeGroups.add(g); renderUi(); }
            @Override public void onOpenAddSheet() { FlxSheets.showAddNodeSheet(FlxMainActivity.this, p, s, this); }
            @Override public void onImportInput(String raw) { FlxActivityActions.importNodesOrSubscription(FlxMainActivity.this, store, rulesStore, v1State, io, main, raw, FlxMainActivity.this::renderUi); }
            @Override public void onScanQr() { FlxActivityActions.launchQrScanner(FlxMainActivity.this, "proxy"); }
            @Override public void onPickQrImage() { FlxActivityActions.launchSaf(FlxMainActivity.this, s, Intent.ACTION_OPEN_DOCUMENT, "image/*", null, FlxActivityActions.REQ_PICK_QR_PROXY); }
            @Override public void onPingAll() { FlxActivityActions.pingNodes(store, io, main, FlxMainActivity.this::renderUi); }
            @Override public void onRefreshSub(String g) { FlxActivityActions.refreshSubscriptionGroup(FlxMainActivity.this, store, rulesStore, v1State, s, g, io, main, FlxMainActivity.this::renderUi); }
            @Override public void onOpenSubMenu(View a, String g) { FlxMainUiWiring.showSubMenu(FlxMainActivity.this, a, p, s, store, rulesStore, v1State, g, io, main, this::onPingAll, FlxMainActivity.this::renderUi); }
            @Override public void onOpenNodeMenu(View a, FlxNode n) { FlxMainUiWiring.showNodeMenu(FlxMainActivity.this, a, p, s, store, n, io, main, () -> onSelectNode(n.id), () -> onRemoveNode(n.id), FlxMainActivity.this::renderUi); }
            @Override public void onSelectNode(String id) { store.setSelectedNodeId(id); store.setExitScope("node:" + id); store.setExitStrategy("manual"); rulesStore.appendLog("me", "node.select", id); renderUi(); }
            @Override public void onRemoveNode(String id) { store.removeNode(id); rulesStore.appendLog("me", "node.remove", id); renderUi(); }
        };
    }

    private ProxyRulesView.Callbacks proxyRuleCallbacks(FlxPalette p, FlxStrings s) {
        return new ProxyRulesView.Callbacks() {
            @Override public void onProbeDomainChanged(String q) { ruleProbeQuery = q; renderUi(); }
            @Override public void onProbeBarSubmit(String t) { ruleProbeTarget = t; renderUi(); }
            @Override public void onSelectRuleGroup(String gid) { store.setRuleGroupId(gid); renderUi(); }
            @Override public void onOpenRuleGroupSheet() { FlxSheets.showRuleGroupSheet(FlxMainActivity.this, p, s, store, rulesStore, v1State, FlxMainActivity.this::renderUi); }
            @Override public void onActionFilterChanged(String f) { ruleActionFilter = f; renderUi(); }
            @Override public void onToggleRuleExpand(String id) { if (!expandedRuleIds.remove(id)) expandedRuleIds.add(id); renderUi(); }
            @Override public void onOpenAddRuleSheet() { FlxSheets.showAddRuleSheet(FlxMainActivity.this, p, s, store, v1State, "", this); }
            @Override public void onOpenAddRuleWithDomain(String d) { FlxSheets.showAddRuleSheet(FlxMainActivity.this, p, s, store, v1State, d, this); }
            @Override public void onOpenEditRuleSheet(UserRule r) { FlxSheets.showEditRuleSheet(FlxMainActivity.this, p, s, store, v1State, r, this); }
            @Override public void onOpenRuleMenu(View a, UserRule r, int i, int t) { FlxSheets.showRuleMenu(a, p, s, r, i, t, this); }
            @Override public void onOpenFallbackMenu() { FlxSheets.showFallbackActionSheet(FlxMainActivity.this, p, s, store, rulesStore, v1State, FlxMainActivity.this::renderUi); }
            @Override public void onOpenRuleDbSheet() { FlxSheets.showRuleDbSheet(FlxMainActivity.this, p, s, v1State, FlxMainActivity.this::renderUi); }
            @Override public void onCheckRuleDbUpdate() { v1State.geoVersion = "v2026.12.24" + s.t("rules.latest_tag"); renderUi(); }
            @Override public void onAddRule(String mt, String val, String out) { rulesStore.addRule(mt, val, out); renderUi(); }
            @Override public void onUpdateRule(String id, String mt, String val, String out) { rulesStore.updateRule(id, mt, val, out); renderUi(); }
            @Override public void onMoveRule(String id, int d) { rulesStore.moveRule(id, d); renderUi(); }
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
            @Override public void onOpenPairGenerateSheet() { FlxSheets.showPairSheet(FlxMainActivity.this, p, s, localServer, "share", "", this); }
            @Override public void onOpenPairInputSheet() { FlxSheets.showPairSheet(FlxMainActivity.this, p, s, localServer, "join", "", this); }
            @Override public void onScanQrPair() { FlxActivityActions.launchQrScanner(FlxMainActivity.this, "pair"); }
            @Override public void onPickQrImage() { FlxActivityActions.launchSaf(FlxMainActivity.this, s, Intent.ACTION_OPEN_DOCUMENT, "image/*", null, FlxActivityActions.REQ_PICK_QR_PAIR); }
            @Override public void onProbeAndPair(String in, String pin) { meshController.probeAndPair(in, pin); }
            @Override public void onGenerateLocalPair() { meshController.startLocalPairingServer(); }
            @Override public void onCopyLocalPair(String t) { meshController.copyToClipboard(t); }
            @Override public void onSelectCircleFilter(String cid) { meshCircleFilter = cid == null ? "all" : cid; renderUi(); }
            @Override public void onOpenCircleSheet(dev.flx.android.model.FlxWave3031Models.CircleItem ed) { FlxCircleEditSheet.show(FlxMainActivity.this, p, s, wave3031Controller.getStore(), ed, FlxMainActivity.this::renderUi); }
            @Override public void onEditDevice(boolean isSelf, boolean preSubnet) { FlxDeviceEditSheet.show(FlxMainActivity.this, p, s, store, rulesStore, v1State, wave3031Controller.getStore().getCircles(), isSelf, preSubnet, FlxMainActivity.this::renderUi); }
        };
    }

    private SettingsTabView.Callbacks settingsCallbacks(FlxPalette p, FlxStrings s) {
        return new SettingsTabView.Callbacks() {
            @Override public void onOpenSubPage(String sub) { openSettingsSubPage(sub); }
            @Override public void onSelectLocale(String loc) {
                store.setLocaleId(loc); rulesStore.appendLog("me", "locale.set", loc);
                if (!FlxStringsExtra.ensurePackAsync(loc, io, main::post, () -> { FlxSheets.dismissActive(); renderUi(); })) { FlxSheets.dismissActive(); renderUi(); }
                else FlxSheets.showLanguageSheet(FlxMainActivity.this, resolvePalette(), FlxStrings.resolve(store.getLocaleId()), store, this);
            }
            @Override public void onOpenLanguageSheet() { FlxSheets.showLanguageSheet(FlxMainActivity.this, p, s, store, this); }
            @Override public void onOpenDnsSheet() { FlxSheets.showDnsSheet(FlxMainActivity.this, p, s, store, FlxMainActivity.this::renderUi); }
            @Override public void onSelectTheme(String th) { store.setThemeId(th); rulesStore.appendLog("me", "theme.set", th); renderUi(); }
            @Override public void onOpenFeedback() { openFeedbackModal(); }
            @Override public void onLogFilterChanged(String f) { logActorFilter = f; renderUi(); }
            @Override public void onLogSearchChanged(String q) { logSearchQuery = q; renderUi(); }
            @Override public void onExportLogs() { FlxActivityActions.exportLogs(FlxMainActivity.this, rulesStore, s); }
            @Override public void onRefreshPermissions() { renderUi(); }
            @Override public void onOpenPermissionGrant(String pk) { FlxActivityActions.handlePermissionGrant(FlxMainActivity.this, pk, FlxMainActivity.this::renderUi); }
            @Override public void onStateChanged() { renderUi(); }
        };
    }

    private FlxV1Panels.V1Callbacks v1Callbacks() {
        FlxStrings ls = FlxStrings.resolve(store.getLocaleId());
        return new FlxV1Panels.V1Callbacks() {
            @Override public void onExportBackupSaf() { FlxActivityActions.launchSaf(FlxMainActivity.this, ls, Intent.ACTION_CREATE_DOCUMENT, FlxV1Models.BACKUP_MIME_TYPE, "flx-backup." + FlxV1Models.BACKUP_EXTENSION, FlxActivityActions.REQ_SAF_EXPORT); }
            @Override public void onImportBackupSaf() { FlxActivityActions.launchSaf(FlxMainActivity.this, ls, Intent.ACTION_OPEN_DOCUMENT, "*/*", null, FlxActivityActions.REQ_SAF_IMPORT); }
            @Override public void onResetPreferences() { store.setRoutingMode("rule"); store.setThemeId("system"); store.setDnsMode("auto"); store.setMixedPort("7890"); store.setAllowLanShare(false); store.setFallbackRelay(""); renderUi(); }
            @Override public void onPickFeedbackImage() { reopenFeedbackAfterImagePick = true; FlxActivityActions.launchSaf(FlxMainActivity.this, ls, Intent.ACTION_OPEN_DOCUMENT, "image/*", null, FlxActivityActions.REQ_PICK_FB_IMG); }
            @Override public void onStateChanged() { renderUi(); }
        };
    }

    private void togglePeerLifecycle() { if ("CONNECTED".equals(store.getPeerLifecycleState())) meshController.disconnectPeerKeepRecord(); else meshController.reconnectSavedPeer(); }
    private void handleScannedOrSharedPayload(String payload, String mode) {
        if ("pair".equals(mode) || payload.startsWith("flx://pair") || payload.startsWith("flx://share")) { currentTab = 2; meshController.probeAndPair(payload, ""); }
        else { currentTab = 1; FlxActivityActions.importNodesOrSubscription(this, store, rulesStore, v1State, io, main, payload, this::renderUi); }
    }
    @Override public void onRequestPermissionsResult(int req, String[] perms, int[] results) { super.onRequestPermissionsResult(req, perms, results); renderUi(); }
    @Override protected void onActivityResult(int req, int res, Intent data) {
        super.onActivityResult(req, res, data);
        if (res != RESULT_OK) { if (req == FlxActivityActions.REQ_PICK_FB_IMG && reopenFeedbackAfterImagePick) { reopenFeedbackAfterImagePick = false; openFeedbackModal(); } return; }
        if (req == FlxActivityActions.REQ_VPN_PREPARE) { FlxActivityActions.startVpnService(this, store); return; }
        if (data == null) return;
        if (req == FlxActivityActions.REQ_SCAN_QR) {
            String sc = data.getStringExtra(FlxQrScannerActivity.EXTRA_RESULT), md = data.getStringExtra(FlxQrScannerActivity.EXTRA_MODE);
            if (sc != null && !sc.trim().isEmpty()) handleScannedOrSharedPayload(sc.trim(), md == null ? "any" : md);
        } else if ((req == FlxActivityActions.REQ_PICK_QR_PROXY || req == FlxActivityActions.REQ_PICK_QR_PAIR) && data.getData() != null) {
            FlxActivityActions.decodeQrFromImageUri(this, data.getData(), FlxStrings.resolve(store.getLocaleId()), io, main, p -> handleScannedOrSharedPayload(p, req == FlxActivityActions.REQ_PICK_QR_PAIR ? "pair" : "proxy"));
        } else if (req == FlxActivityActions.REQ_PICK_FB_IMG && data.getData() != null) {
            if (v1State.feedbackScreenshots.size() < 4) v1State.feedbackScreenshots.add("IMG_" + (v1State.feedbackScreenshots.size() + 1) + ".png");
            if (reopenFeedbackAfterImagePick) { reopenFeedbackAfterImagePick = false; openFeedbackModal(); }
        } else if (req == FlxActivityActions.REQ_SAF_EXPORT && data.getData() != null) { v1State.lastBackupStatus = FlxV1Models.buildBackupExportRpc(data.getData().toString()); renderUi(); }
        else if (req == FlxActivityActions.REQ_SAF_IMPORT && data.getData() != null) { v1State.lastBackupStatus = FlxV1Models.buildBackupImportRpc(data.getData().toString()); renderUi(); }
    }
}
