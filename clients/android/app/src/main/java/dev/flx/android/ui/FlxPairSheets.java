// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Typeface;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.mesh.FlxNearbyDiscoveryBridge;
import dev.flx.android.mesh.FlxNearbyDiscoveryBridge.NearbyDevice;
import dev.flx.android.mesh.FlxNearbyDiscoveryBridge.PairInputMatch;
import dev.flx.android.mesh.MeshLocalServer;
import dev.flx.android.mesh.PairingCodec;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.Executors;

/**
 * 1:1 `flx-design.html` & `mgo`-aligned Add Device / Share Link modal for Android:
 * - Pinned pure-text 2-tab switch (`添加设备` | `分享链接`, ZERO icons inside segment).
 * - Default Tab = `join` (`添加设备`) on ALL `+` / pair triggers; ONLY explicit `↑ 分享链接` opens `share`.
 * - Tab 1 (`join`): monospace input with inline `×`, `[粘贴] [图片] [扫码]` + live green auto-detect badge.
 * - Tab 2 (`share`): 2-line Target LAN bar, white QR, `配对链接` 1st + `配对短码` 2nd with embedded copy icon,
 *   collapsible Custom Relay, sticky footer `重新生成` + `复制链接`.
 * - Shared bottom `附近的设备` section (capped at `116dp` 2.5 rows) + in-modal `连接帮助` & 6-digit SAS.
 */
final class FlxPairSheets {
    private FlxPairSheets() { }

    static Dialog show(
        Activity act, FlxPalette p, FlxStrings s, MeshLocalServer localServer,
        String initialTab, String prefillInput, MeshTabView.Callbacks cb
    ) {
        final String[] tab = {"share".equals(initialTab) || "gen".equals(initialTab) ? "share" : "join"};
        final String[] subView = {"main"}; // main | help | sas
        final String[] helpSelected = {""};
        final int[] helpServerTab = {0};
        final boolean[] showRelay = {false};
        final String[] customRelay = {""};
        final String[] inputDraft = {prefillInput == null ? "" : prefillInput};
        final boolean[] scanning = {false};
        final List<NearbyDevice> nearbyList = new ArrayList<>();
        final NearbyDevice[] activeSasDev = {null};
        final boolean[] allowSubnet = {false};
        final boolean[] allowExit = {false};
        final PairingCodec.PairingSession[] sessionRef = {ensureActiveSession(localServer, cb)};
        final Dialog[] dlg = new Dialog[1];
        final Handler main = new Handler(Looper.getMainLooper());

        LinearLayout subHeadHost = new LinearLayout(act);
        subHeadHost.setOrientation(LinearLayout.VERTICAL);
        LinearLayout bodyHost = new LinearLayout(act);
        bodyHost.setOrientation(LinearLayout.VERTICAL);
        LinearLayout footerHost = new LinearLayout(act);
        footerHost.setOrientation(LinearLayout.HORIZONTAL);

        final Runnable[] rebuildRef = new Runnable[1];
        final Runnable refreshNearby = () -> {
            scanning[0] = true;
            if (rebuildRef[0] != null) rebuildRef[0].run();
            Executors.newSingleThreadExecutor().execute(() -> {
                List<NearbyDevice> found = FlxNearbyDiscoveryBridge.discoverNearby(400);
                main.post(() -> {
                    nearbyList.clear();
                    nearbyList.addAll(found);
                    scanning[0] = false;
                    if (dlg[0] != null && dlg[0].isShowing() && rebuildRef[0] != null) rebuildRef[0].run();
                });
            });
        };

        rebuildRef[0] = new Runnable() {
            @Override
            public void run() {
                subHeadHost.removeAllViews();
                bodyHost.removeAllViews();
                footerHost.removeAllViews();

                if ("main".equals(subView[0])) {
                    // Pure-text top 2-tab segmented control (ZERO icons inside segment!)
                    LinearLayout tabBar = FlxUiKit.segmentedControl(
                        act, p,
                        new String[]{"join", "share"},
                        s.isZh() ? new String[]{"\u6DFB\u52A0\u8BBE\u5907", "\u5206\u4EAB\u94FE\u63A5"}
                                 : new String[]{"Add Device", "Share Link"},
                        tab[0],
                        k -> { tab[0] = k; run(); }
                    );
                    tabBar.setLayoutParams(new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                    ));
                    subHeadHost.addView(tabBar);

                    if ("join".equals(tab[0])) {
                        buildJoinBody(act, p, s, inputDraft, bodyHost, footerHost, cb, dlg);
                    } else {
                        FlxPairShareView.buildShareBody(act, p, s, sessionRef, showRelay, customRelay, bodyHost, footerHost, localServer, cb, dlg, this);
                    }

                    // Shared bottom Nearby Devices section across BOTH tabs
                    bodyHost.addView(FlxPairSubViews.buildNearbySection(act, p, s, scanning[0], nearbyList,
                        new FlxPairSubViews.NearbyActions() {
                            @Override public void onOpenHelp() { subView[0] = "help"; helpSelected[0] = ""; run(); }
                            @Override public void onRefreshNearby() { refreshNearby.run(); }
                            @Override public void onSelectNearby(NearbyDevice dev) {
                                if (dev.trusted) {
                                    FlxToast.show(dlg[0], act, (s.isZh() ? "\u5DF2\u76F4\u8FDE " : "Connected ") + dev.displayName);
                                    if (cb != null) cb.onProbeAndPair(dev.lanIp + ":" + dev.port, "");
                                    if (dlg[0] != null) dlg[0].dismiss();
                                } else {
                                    activeSasDev[0] = dev;
                                    subView[0] = "sas";
                                    run();
                                }
                            }
                        }));
                } else if ("help".equals(subView[0])) {
                    PairingCodec.PairingSession sess = sessionRef[0];
                    FlxPairSubViews.buildHelpView(act, p, s, dlg[0], sess.uri, formatPairDisplayCode(sess),
                        helpSelected, helpServerTab, bodyHost, footerHost,
                        () -> { subView[0] = "main"; run(); }, this);
                } else if ("sas".equals(subView[0])) {
                    FlxPairSubViews.buildSasView(act, p, s, dlg[0], activeSasDev[0], false, allowSubnet, allowExit,
                        bodyHost, footerHost,
                        () -> { subView[0] = "main"; run(); },
                        () -> {
                            if (activeSasDev[0] != null && cb != null) {
                                cb.onProbeAndPair(activeSasDev[0].lanIp + ":" + activeSasDev[0].port, "");
                            }
                            if (dlg[0] != null) dlg[0].dismiss();
                        });
                }
            }
        };
        rebuildRef[0].run();

        String sheetTitle = s.isZh() ? "\u6DFB\u52A0\u8BBE\u5907" : "Add Device";
        dlg[0] = FlxUiBars.showBottomSheet(act, p, sheetTitle, null, subHeadHost, bodyHost, footerHost, false);
        refreshNearby.run();
        return dlg[0];
    }

    private static PairingCodec.PairingSession ensureActiveSession(MeshLocalServer server, MeshTabView.Callbacks cb) {
        PairingCodec.PairingSession active = server != null ? server.getActiveSession() : null;
        if (active != null) return active;
        if (cb != null) cb.onGenerateLocalPair();
        return PairingCodec.createLocalSession(PairingCodec.detectLocalIpv4(), 18443, 600);
    }

    private static void buildJoinBody(
        Activity act, FlxPalette p, FlxStrings s,
        String[] inputDraft, LinearLayout body, LinearLayout footer,
        MeshTabView.Callbacks cb, Dialog[] dlg
    ) {
        boolean zh = s.isZh();
        String hint = zh
            ? "\u8F93\u5165\u914D\u5BF9\u94FE\u63A5\u3001\u914D\u5BF9\u77ED\u7801\uFF0C\u6216\u5C40\u57DF\u7F51 IP\u2026"
            : "Enter pair link, pair short code, or LAN IP...";

        FrameLayout inputWrap = new FrameLayout(act);
        LinearLayout.LayoutParams inLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        inLp.bottomMargin = FlxUiKit.dp(act, 8);
        inputWrap.setLayoutParams(inLp);

        EditText input = FlxUiKit.inputField(act, p, hint, inputDraft[0]);
        input.setSingleLine(false);
        input.setMinHeight(FlxUiKit.dp(act, 82));
        input.setGravity(Gravity.TOP | Gravity.START);
        input.setTypeface(Typeface.MONOSPACE);
        input.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 34), FlxUiKit.dp(act, 9));
        inputWrap.addView(input);

        // Top-right inline `x` clear button
        ImageView clearBtn = new ImageView(act);
        clearBtn.setImageDrawable(FlxIcons.create(FlxIcons.Kind.CLOSE, p.textMuted, FlxUiKit.dp(act, 14)));
        int cbSz = FlxUiKit.dp(act, 26);
        FrameLayout.LayoutParams cbLp = new FrameLayout.LayoutParams(cbSz, cbSz, Gravity.TOP | Gravity.END);
        cbLp.topMargin = FlxUiKit.dp(act, 6);
        cbLp.setMarginEnd(FlxUiKit.dp(act, 6));
        clearBtn.setLayoutParams(cbLp);
        clearBtn.setPadding(FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6), FlxUiKit.dp(act, 6));
        clearBtn.setVisibility(inputDraft[0].isEmpty() ? View.GONE : View.VISIBLE);
        clearBtn.setOnClickListener(v -> { input.setText(""); inputDraft[0] = ""; });
        inputWrap.addView(clearBtn);
        body.addView(inputWrap);

        // Action row: left [Paste] [Image] [Scan], right inline green auto-detect badge
        LinearLayout actRow = new LinearLayout(act);
        actRow.setOrientation(LinearLayout.HORIZONTAL);
        actRow.setGravity(Gravity.CENTER_VERTICAL);

        actRow.addView(compactActionChip(act, p, FlxIcons.Kind.CLIPBOARD, s.t("common.paste"), v -> {
            String clip = readClipboard(act);
            if (!clip.isEmpty()) {
                input.setText(clip);
                input.setSelection(clip.length());
            } else {
                FlxToast.show(dlg[0], act, zh ? "\u526A\u8D34\u677F\u4E3A\u7A7A" : "Clipboard is empty");
            }
        }));
        actRow.addView(compactActionChip(act, p, FlxIcons.Kind.IMAGE, s.t("common.image"), v -> {
            if (dlg[0] != null) dlg[0].dismiss();
            if (cb != null) cb.onPickQrImage();
        }));
        actRow.addView(compactActionChip(act, p, FlxIcons.Kind.SCAN, s.t("common.scan"), v -> {
            if (dlg[0] != null) dlg[0].dismiss();
            if (cb != null) cb.onScanQrPair();
        }));

        View spacer = new View(act);
        spacer.setLayoutParams(new LinearLayout.LayoutParams(0, 1, 1f));
        actRow.addView(spacer);

        TextView badge = new TextView(act);
        badge.setTextSize(TypedValue.COMPLEX_UNIT_SP, 10.5f);
        badge.setTextColor(p.statusSuccess);
        badge.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        badge.setBackground(FlxUiKit.roundedRect(act, p.isLightSurface ? 0x1A157A4B : 0x263DD68C, 0, 999));
        badge.setPadding(FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 3), FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 3));
        badge.setSingleLine(true);
        actRow.addView(badge);
        body.addView(actRow);

        Runnable syncBadge = () -> {
            String txt = input.getText().toString();
            inputDraft[0] = txt;
            clearBtn.setVisibility(txt.isEmpty() ? View.GONE : View.VISIBLE);
            PairInputMatch m = FlxNearbyDiscoveryBridge.detectPairInput(txt);
            if ("none".equals(m.kind)) {
                badge.setVisibility(View.GONE);
            } else {
                badge.setText(zh ? m.badgeZh : m.badgeEn);
                badge.setVisibility(View.VISIBLE);
            }
        };
        syncBadge.run();
        input.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence cs, int a, int b, int c) { }
            @Override public void onTextChanged(CharSequence cs, int a, int b, int c) { syncBadge.run(); }
            @Override public void afterTextChanged(Editable e) { }
        });

        // Sticky footer: Cancel + Connect Device
        TextView cancel = FlxUiKit.secondaryButton(act, p, s.t("common.cancel"), v -> {
            if (dlg[0] != null) dlg[0].dismiss();
        });
        LinearLayout.LayoutParams c1 = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        c1.setMarginEnd(FlxUiKit.dp(act, 8));
        cancel.setLayoutParams(c1);
        footer.addView(cancel);

        TextView connectBtn = FlxUiKit.primaryButton(act, p, zh ? "\u8FDE\u63A5\u8BBE\u5907" : "Connect Device", v -> {
            String raw = input.getText().toString().trim();
            if (!raw.isEmpty()) {
                if (cb != null) cb.onProbeAndPair(raw, "");
                if (dlg[0] != null) dlg[0].dismiss();
            } else {
                FlxToast.show(dlg[0], act, zh ? "\u8BF7\u8F93\u5165\u914D\u5BF9\u94FE\u63A5\u6216\u914D\u5BF9\u77ED\u7801" : "Enter pair link or pair short code");
            }
        });
        connectBtn.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.3f));
        footer.addView(connectBtn);
    }

    private static View compactActionChip(Activity act, FlxPalette p, FlxIcons.Kind icon, String label, View.OnClickListener onClick) {
        LinearLayout chip = new LinearLayout(act);
        chip.setOrientation(LinearLayout.HORIZONTAL);
        chip.setGravity(Gravity.CENTER_VERTICAL);
        chip.setBackground(FlxUiKit.pressableRect(act, p.bgExpand, p.borderHairline, 7, !p.isLightSurface, false));
        chip.setPadding(FlxUiKit.dp(act, 8), FlxUiKit.dp(act, 5), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 5));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        lp.setMarginEnd(FlxUiKit.dp(act, 6)); chip.setLayoutParams(lp);
        ImageView iv = new ImageView(act);
        iv.setImageDrawable(FlxIcons.create(icon, p.textSecondary, FlxUiKit.dp(act, 13)));
        LinearLayout.LayoutParams iLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 13), FlxUiKit.dp(act, 13));
        iLp.setMarginEnd(FlxUiKit.dp(act, 4)); iv.setLayoutParams(iLp);
        chip.addView(iv);
        chip.addView(FlxUiKit.label(act, p, label, 11, true));
        chip.setOnClickListener(onClick);
        return chip;
    }

    static String formatPairDisplayCode(PairingCodec.PairingSession sess) {
        String raw = sess.shortCode == null ? "" : sess.shortCode.replace("-", "");
        return raw.length() >= 8 ? ("FLX-" + raw.substring(0, 4) + "-" + raw.substring(4, 8)) : ("FLX-" + sess.pin);
    }

    static void copyAndToast(Dialog dlg, Activity act, String text, String toastMsg) {
        ClipboardManager cm = (ClipboardManager) act.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-pair", text));
        FlxToast.show(dlg, act, toastMsg);
    }

    static String readClipboard(Context ctx) {
        try {
            ClipboardManager cm = (ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null && cm.hasPrimaryClip() && cm.getPrimaryClip() != null && cm.getPrimaryClip().getItemCount() > 0) {
                CharSequence cs = cm.getPrimaryClip().getItemAt(0).coerceToText(ctx);
                return cs == null ? "" : cs.toString().trim();
            }
        } catch (Throwable ignored) { }
        return "";
    }
}
