// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Handler;
import android.widget.Toast;
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxFeedbackSanitizer;
import dev.flx.android.model.FlxFeedbackSanitizer.FeedbackPreview;
import dev.flx.android.model.FlxFeedbackSanitizer.SubmitDecision;
import dev.flx.android.model.FlxJsonLite;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxWave3031Models;
import dev.flx.android.model.FlxWave3031Store;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.ExecutorService;

/**
 * UI controller encapsulating Wave 30 (Sovereign Feedback) & Wave 31 (Circles + Outbound Groups)
 * interactions so `FlxMainActivity` remains compact and modular (<= 400 lines).
 */
public final class FlxWave3031Controller {
    private final Activity activity;
    private final FlxStateStore stateStore;
    private final FlxWave3031Store w31Store;
    private final ExecutorService io;
    private final Handler main;
    private final Runnable onStateChanged;

    public boolean showAdvancedCircle = false;
    public boolean showGroupBuilder = false;
    public boolean draftStrictHold = true;
    public final Set<String> draftPoolNodeIds = new LinkedHashSet<>();

    public boolean showFeedbackPanel = false;
    public String feedbackKind = "bug";
    public String feedbackDraftSummary = "";
    public FeedbackPreview feedbackPreview = null;
    public boolean feedbackConsented = false;
    public String feedbackStatusNote = "";

    public FlxWave3031Controller(
        Activity activity,
        FlxStateStore stateStore,
        FlxWave3031Store w31Store,
        ExecutorService io,
        Handler main,
        Runnable onStateChanged
    ) {
        this.activity = activity;
        this.stateStore = stateStore;
        this.w31Store = w31Store;
        this.io = io;
        this.main = main;
        this.onStateChanged = onStateChanged;
    }

    public FlxWave3031Store getStore() {
        return w31Store;
    }

    public FlxWave3031Views.CircleCallbacks circleCallbacks() {
        return new FlxWave3031Views.CircleCallbacks() {
            @Override public void onSelectCircle(String circleId) {
                w31Store.setSelectedCircleId(circleId);
                onStateChanged.run();
            }
            @Override public void onCycleVpnShare(String circleId) {
                w31Store.cycleCircleVpnShare(circleId);
                onStateChanged.run();
            }
            @Override public void onCreateCircle(String displayName) {
                w31Store.createCircle(displayName);
                showAdvancedCircle = false;
                onStateChanged.run();
            }
            @Override public void onToggleAdvancedCircle() {
                showAdvancedCircle = !showAdvancedCircle;
                onStateChanged.run();
            }
        };
    }

    public FlxWave3031Views.GroupCallbacks groupCallbacks() {
        return new FlxWave3031Views.GroupCallbacks() {
            @Override public void onTogglePoolNode(String nodeId) {
                if (!draftPoolNodeIds.remove(nodeId)) {
                    draftPoolNodeIds.add(nodeId);
                }
                onStateChanged.run();
            }
            @Override public void onToggleDraftStrictHold() {
                draftStrictHold = !draftStrictHold;
                onStateChanged.run();
            }
            @Override public void onCreateGroup(String name) {
                if (draftPoolNodeIds.isEmpty()) {
                    Toast.makeText(activity, FlxStrings.resolve(stateStore.getLocaleId()).t("w31.select_node_hint"), Toast.LENGTH_SHORT).show();
                    return;
                }
                w31Store.upsertGroup(name, new ArrayList<>(draftPoolNodeIds), FlxWave3031Models.STRATEGY_FASTEST, draftStrictHold);
                draftPoolNodeIds.clear();
                showGroupBuilder = false;
                onStateChanged.run();
            }
            @Override public void onToggleGroupEnabled(String groupId) {
                w31Store.toggleGroupEnabled(groupId);
                onStateChanged.run();
            }
            @Override public void onToggleGroupStrictHold(String groupId) {
                w31Store.toggleGroupStrictHold(groupId);
                onStateChanged.run();
            }
            @Override public void onDeleteGroup(String groupId) {
                w31Store.deleteGroup(groupId);
                onStateChanged.run();
            }
            @Override public void onToggleGroupBuilder() {
                showGroupBuilder = !showGroupBuilder;
                onStateChanged.run();
            }
        };
    }

    public FlxWave3031Views.FeedbackCallbacks feedbackCallbacks() {
        return new FlxWave3031Views.FeedbackCallbacks() {
            @Override public void onToggleFeedbackPanel() {
                showFeedbackPanel = !showFeedbackPanel;
                onStateChanged.run();
            }
            @Override public void onSelectKind(String kind) {
                feedbackKind = kind;
                feedbackPreview = null;
                feedbackConsented = false;
                onStateChanged.run();
            }
            @Override public void onSummaryChanged(String summary) {
                feedbackDraftSummary = summary == null ? "" : summary;
                if (feedbackPreview != null || feedbackConsented) {
                    feedbackPreview = null;
                    feedbackConsented = false;
                    onStateChanged.run();
                }
            }
            @Override public void onGeneratePreview(String summary) {
                feedbackDraftSummary = summary;
                feedbackConsented = false;
                if (summary.isEmpty()) {
                    feedbackStatusNote = "EmptySummary";
                    onStateChanged.run();
                    return;
                }
                List<String> knownHosts = collectKnownHosts();
                if (FlxFfiBridge.isNativeAvailable()) {
                    long eng = FlxFfiBridge.createEngineOrFallback("{}");
                    if (eng != 0L) {
                        try {
                            String rpcReq = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"feedback.preview\",\"params\":{\"actor_kind\":\"human\",\"actor_id\":\"android-ui\",\"trust\":\"trusted_user\",\"kind\":\""
                                + FlxJsonLite.escapeJsonString(feedbackKind)
                                + "\",\"summary\":\"" + FlxJsonLite.escapeJsonString(summary) + "\"}}";
                            String rpcResp = FlxFfiBridge.handleRpcOrFallback(eng, rpcReq, null, "rule", "auto:fastest");
                            if (rpcResp != null && rpcResp.contains("\"ok\":true") && rpcResp.contains("\"redaction_verified\":true")) {
                                feedbackPreview = FlxFeedbackSanitizer.buildPreview(
                                    feedbackKind, summary, stateStore.getLocaleId(), stateStore.getThemeId(), knownHosts
                                );
                                feedbackStatusNote = "FFI PREVIEW READY (" + feedbackPreview.id + ")";
                                onStateChanged.run();
                                return;
                            }
                        } finally {
                            FlxFfiBridge.stopAndDestroyOrFallback(eng);
                        }
                    }
                }
                feedbackPreview = FlxFeedbackSanitizer.buildPreview(
                    feedbackKind, summary, stateStore.getLocaleId(), stateStore.getThemeId(), knownHosts
                );
                feedbackStatusNote = feedbackPreview.redaction.verified
                    ? ("PREVIEW READY (" + feedbackPreview.id + ")")
                    : ("REDACTION BLOCKED: " + feedbackPreview.redaction.verificationError);
                onStateChanged.run();
            }
            @Override public void onSetConsent(boolean consented) {
                feedbackConsented = consented;
                onStateChanged.run();
            }
            @Override public void onSubmitAnonymousRelay() {
                SubmitDecision dec = FlxFeedbackSanitizer.checkSubmissionGate(
                    feedbackConsented, FlxFeedbackSanitizer.CHANNEL_ANONYMOUS_RELAY, feedbackPreview
                );
                if (!dec.allowed) {
                    feedbackStatusNote = dec.code;
                    onStateChanged.run();
                    return;
                }
                final FeedbackPreview snap = feedbackPreview;
                final List<String> knownHosts = collectKnownHosts();
                // Fail-closed re-verification before any network I/O
                String verifyErr = FlxFeedbackSanitizer.verifyClean(snap.jsonPlaintext, knownHosts);
                if (!snap.redaction.verified || verifyErr != null) {
                    feedbackStatusNote = "INVALID_ARGUMENT:RedactionVerificationFailed";
                    onStateChanged.run();
                    return;
                }
                io.submit(() -> {
                    String note = null;
                    if (FlxFfiBridge.isNativeAvailable()) {
                        long eng = FlxFfiBridge.createEngineOrFallback("{}");
                        if (eng != 0L) {
                            try {
                                String rpcReq = "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"feedback.submit\",\"params\":{\"actor_kind\":\"human\",\"actor_id\":\"android-ui\",\"trust\":\"trusted_user\",\"channel\":\"anonymous-relay\",\"user_consented\":true,\"kind\":\""
                                    + FlxJsonLite.escapeJsonString(snap.kind)
                                    + "\",\"summary\":\"" + FlxJsonLite.escapeJsonString(snap.sanitizedSummary) + "\"}}";
                                String rpcResp = FlxFfiBridge.handleRpcOrFallback(eng, rpcReq, null, "rule", "auto:fastest");
                                if (rpcResp != null && rpcResp.contains("\"ok\":true")) {
                                    note = "FFI RELAY OK (" + snap.id + ")";
                                } else {
                                    note = "FFI RELAY REJECTED (" + snap.id + ")";
                                }
                            } finally {
                                FlxFfiBridge.stopAndDestroyOrFallback(eng);
                            }
                        }
                    }
                    if (note == null) {
                        // Offline fallback path: only POST when independent verifyClean succeeded
                        if (FlxFeedbackSanitizer.verifyClean(snap.jsonPlaintext, knownHosts) != null) {
                            note = "BLOCKED BY VERIFY_CLEAN (" + snap.id + ")";
                        } else {
                            try {
                                HttpURLConnection conn = (HttpURLConnection) new URL(snap.relayEndpoint).openConnection();
                                conn.setRequestMethod("POST");
                                conn.setConnectTimeout(4000);
                                conn.setReadTimeout(4000);
                                conn.setDoOutput(true);
                                conn.setRequestProperty("Content-Type", "application/json");
                                byte[] body = snap.jsonPlaintext.getBytes(StandardCharsets.UTF_8);
                                try (OutputStream os = conn.getOutputStream()) { os.write(body); }
                                note = "RELAY HTTP " + conn.getResponseCode() + " (" + snap.id + ")";
                            } catch (Exception e) {
                                note = "RELAY OFFLINE (" + snap.id + ")";
                            }
                        }
                    }
                    final String finalNote = note;
                    main.post(() -> { feedbackStatusNote = finalNote; onStateChanged.run(); });
                });
            }
            @Override public void onOpenGithubIssue() {
                SubmitDecision dec = FlxFeedbackSanitizer.checkSubmissionGate(
                    feedbackConsented, FlxFeedbackSanitizer.CHANNEL_GITHUB_URL, feedbackPreview
                );
                if (!dec.allowed) {
                    feedbackStatusNote = dec.code;
                    onStateChanged.run();
                    return;
                }
                String url = feedbackPreview.githubIssueUrl;
                if (url == null || !url.startsWith("https://github.com/") || containsControlChar(url)) {
                    feedbackStatusNote = "INVALID_ARGUMENT:UnsafeUrl";
                    onStateChanged.run();
                    return;
                }
                try {
                    activity.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
                    feedbackStatusNote = "GITHUB OPENED (" + feedbackPreview.id + ")";
                } catch (Exception e) {
                    copyBundle(url, "GITHUB URL COPIED");
                }
                onStateChanged.run();
            }
            @Override public void onCopyMailtoBundle() {
                SubmitDecision dec = FlxFeedbackSanitizer.checkSubmissionGate(
                    feedbackConsented, FlxFeedbackSanitizer.CHANNEL_MAILTO, feedbackPreview
                );
                if (!dec.allowed) {
                    feedbackStatusNote = dec.code;
                    onStateChanged.run();
                    return;
                }
                copyBundle(feedbackPreview.markdownBundle, "EMAIL BUNDLE COPIED (" + feedbackPreview.id + ")");
                onStateChanged.run();
            }
        };
    }

    private List<String> collectKnownHosts() {
        List<String> knownHosts = new ArrayList<>();
        for (FlxNode n : stateStore.getNodes()) {
            if (n.server != null && !n.server.isEmpty()) knownHosts.add(n.server);
        }
        return knownHosts;
    }

    private static boolean containsControlChar(String s) {
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c < 0x20 || c == 0x7F) return true;
        }
        return false;
    }

    private void copyBundle(String text, String note) {
        ClipboardManager cm = (ClipboardManager) activity.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm != null) {
            cm.setPrimaryClip(ClipData.newPlainText("flx-feedback", text));
        }
        feedbackStatusNote = note;
    }
}
