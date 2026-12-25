// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Typeface;
import android.text.InputType;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import dev.flx.android.ui.FlxOpenAccessCatalog.OpenAccessState;
import dev.flx.android.vpn.FlxVpnService;
import java.util.Set;

/**
 * 1:1 confirmed `flx-design.html` Mobile Settings -> Open Access (`m.sub === 'cliMcp'`) view.
 * Renders the `接入` tab (with `1.55fr : 1fr` endpoint/client selector so LAN IPs never truncate,
 * honest VPN keep-alive badge, snippet copy, URL schemes) and dispatches `能力`/`权限` to
 * `FlxOpenAccessPermsView`.
 */
final class FlxOpenAccessView {
    interface Callbacks {
        void onStateChanged();
        void onJumpToAiLogs(String searchQuery);
    }

    private static final String[][] CLIENTS = {
        {"json", "JSON"}, {"claude", "Claude Code"}, {"cursor", "Cursor"},
        {"codex", "Codex"}, {"gemini", "Gemini CLI"}, {"orca", "Orca"},
        {"antigravity", "Antigravity"}, {"windsurf", "Windsurf"}, {"opencode", "OpenCode"}
    };

    private FlxOpenAccessView() { }

    static View build(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store,
        V1RuntimeState v1, OpenAccessState oa, Set<String> expandedCaps, Callbacks cb
    ) {
        if ("caps".equals(oa.activeTab)) return FlxOpenAccessPermsView.buildCapsTab(act, p, s, oa, expandedCaps, cb);
        if ("perms".equals(oa.activeTab)) return FlxOpenAccessPermsView.buildPermsTab(act, p, s, oa, cb);
        return buildConnectTab(act, p, s, store, v1, oa, cb);
    }

    private static View buildConnectTab(
        Activity act, FlxPalette p, FlxStrings s, FlxStateStore store,
        V1RuntimeState v1, OpenAccessState oa, Callbacks cb
    ) {
        LinearLayout root = new LinearLayout(act);
        root.setOrientation(LinearLayout.VERTICAL);

        String lanIp = PairingCodec.detectLocalIpv4();
        int port = v1.openAccessHttpPort > 0 ? v1.openAccessHttpPort : 7891;
        boolean vpnAlive = FlxVpnService.isTunnelActive() || !store.getPeerName().isEmpty();

        root.addView(HomeTabView.sectionHeader(act, p, s.t("set.oa_sec")));
        LinearLayout card = FlxUiKit.mobCard(act, p);

        // Single-row HTTP interface: title+sub on left, [port][switch] right-aligned on same row
        LinearLayout httpRow = new LinearLayout(act);
        httpRow.setOrientation(LinearLayout.HORIZONTAL);
        httpRow.setGravity(Gravity.CENTER_VERTICAL);
        httpRow.setPaddingRelative(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 11), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 11));
        LinearLayout hMeta = new LinearLayout(act);
        hMeta.setOrientation(LinearLayout.VERTICAL);
        hMeta.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        hMeta.addView(FlxUiKit.label(act, p, s.t("set.oa_http"), 13, false));
        String hSub = v1.openAccessHttpEnabled
            ? (s.t("oa.http_on_prefix") + lanIp + ":" + port + s.t("oa.http_on_suffix"))
            : s.t("set.oa_http_sub");
        hMeta.addView(FlxUiKit.muted(act, p, hSub, 11));
        ((LinearLayout.LayoutParams) hMeta.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 8));
        httpRow.addView(hMeta);

        if (v1.openAccessHttpEnabled) {
            EditText portEt = FlxUiKit.inputField(act, p, "7891", String.valueOf(port));
            portEt.setInputType(InputType.TYPE_CLASS_NUMBER);
            portEt.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
            portEt.setTypeface(Typeface.MONOSPACE);
            portEt.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
            portEt.setMinHeight(FlxUiKit.dp(act, 28));
            portEt.setPadding(FlxUiKit.dp(act, 8), 0, FlxUiKit.dp(act, 8), 0);
            LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(FlxUiKit.dp(act, 62), FlxUiKit.dp(act, 28));
            pLp.setMarginEnd(FlxUiKit.dp(act, 8));
            portEt.setLayoutParams(pLp);
            portEt.setOnFocusChangeListener((v, hf) -> {
                if (!hf) {
                    try { v1.openAccessHttpPort = Integer.parseInt(portEt.getText().toString().trim()); cb.onStateChanged(); }
                    catch (Exception ignored) { }
                }
            });
            httpRow.addView(portEt);
        }
        httpRow.addView(FlxUiKit.pillSwitch(act, p, v1.openAccessHttpEnabled, true, 0, v -> {
            v1.openAccessHttpEnabled = !v1.openAccessHttpEnabled;
            cb.onStateChanged();
        }));
        card.addView(httpRow);

        if (v1.openAccessHttpEnabled) {
            LinearLayout statusBox = new LinearLayout(act);
            statusBox.setOrientation(LinearLayout.VERTICAL);
            statusBox.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 8));
            statusBox.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 9));
            LinearLayout.LayoutParams sbLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            sbLp.setMargins(FlxUiKit.dp(act, 12), 0, FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
            statusBox.setLayoutParams(sbLp);

            boolean lanAllowed = v1.openAccessLanCircles.contains("default");
            LinearLayout wlRow = new LinearLayout(act);
            wlRow.setOrientation(LinearLayout.HORIZONTAL);
            wlRow.setGravity(Gravity.CENTER_VERTICAL);
            TextView wlLbl = FlxUiKit.muted(act, p, s.t("oa.vlan_wl"), 11);
            wlLbl.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            wlRow.addView(wlLbl);
            TextView chip = FlxUiKit.monoBadge(act, p,
                (lanAllowed ? "\u2713 " : "") + s.t("mesh.default_lan") + " " + store.getMeshVirtualIp(),
                lanAllowed ? p.bgCard : p.bgSubtle, lanAllowed ? p.textPrimary : p.textSecondary);
            chip.setOnClickListener(v -> {
                if (lanAllowed) v1.openAccessLanCircles.remove("default");
                else v1.openAccessLanCircles.add("default");
                cb.onStateChanged();
            });
            wlRow.addView(chip);
            statusBox.addView(wlRow);
            statusBox.addView(FlxUiKit.hairline(act, p, 7));

            LinearLayout aliveRow = new LinearLayout(act);
            aliveRow.setOrientation(LinearLayout.HORIZONTAL);
            aliveRow.setGravity(Gravity.CENTER_VERTICAL);
            View dot = FlxUiKit.statusDot(act, vpnAlive ? p.statusSuccess : p.textMuted, 6);
            ((LinearLayout.LayoutParams) dot.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 6));
            aliveRow.addView(dot);
            aliveRow.addView(FlxUiKit.muted(act, p, vpnAlive ? s.t("oa.bg_alive") : s.t("oa.bg_standby"), 11));
            statusBox.addView(aliveRow);
            card.addView(statusBox);
        }

        card.addView(FlxUiKit.hairline(act, p, 0));

        LinearLayout tRow = new LinearLayout(act);
        tRow.setOrientation(LinearLayout.HORIZONTAL);
        tRow.setGravity(Gravity.CENTER_VERTICAL);
        tRow.setPaddingRelative(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10));
        LinearLayout tMeta = new LinearLayout(act);
        tMeta.setOrientation(LinearLayout.VERTICAL);
        tMeta.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        tMeta.addView(FlxUiKit.label(act, p, s.t("set.oa_timeout"), 13, false));
        tMeta.addView(FlxUiKit.muted(act, p, s.t("oa.timeout_sub"), 11));
        ((LinearLayout.LayoutParams) tMeta.getLayoutParams()).setMarginEnd(FlxUiKit.dp(act, 8));
        tRow.addView(tMeta);
        EditText tIn = FlxUiKit.inputField(act, p, "15", String.valueOf(v1.openAccessTimeoutSec));
        tIn.setInputType(InputType.TYPE_CLASS_NUMBER);
        tIn.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        tIn.setTypeface(Typeface.MONOSPACE);
        tIn.setMinHeight(FlxUiKit.dp(act, 28));
        tIn.setPadding(FlxUiKit.dp(act, 8), 0, FlxUiKit.dp(act, 8), 0);
        tIn.setLayoutParams(new LinearLayout.LayoutParams(FlxUiKit.dp(act, 62), FlxUiKit.dp(act, 28)));
        tIn.setOnFocusChangeListener((v, hf) -> {
            if (!hf) { try { v1.openAccessTimeoutSec = Integer.parseInt(tIn.getText().toString().trim()); } catch (Exception ignored) { } }
        });
        tRow.addView(tIn);
        card.addView(tRow);
        root.addView(card);

        // Section 2: Client Config Snippet (1.55fr : 1fr ratio so full LAN IP never truncates)
        root.addView(HomeTabView.sectionHeader(act, p, s.t("oa.client_cfg_sec")));
        LinearLayout cfgCard = FlxUiKit.mobCard(act, p);
        if (!v1.openAccessHttpEnabled) {
            TextView offMsg = FlxUiKit.muted(act, p, s.t("oa.http_off_msg"), 12);
            offMsg.setPadding(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 14));
            cfgCard.addView(offMsg);
        } else {
            String host = "http:local".equals(oa.selectedEndpoint) ? "127.0.0.1"
                : ("http:mesh".equals(oa.selectedEndpoint) ? store.getMeshVirtualIp() : lanIp);
            String epLabel = "http:local".equals(oa.selectedEndpoint) ? (s.t("oa.ep_local") + "127.0.0.1")
                : ("http:mesh".equals(oa.selectedEndpoint) ? (s.t("mesh.default_lan") + " " + store.getMeshVirtualIp())
                : (s.t("oa.ep_lan") + lanIp));
            String clientName = findClientName(oa.selectedClient);

            LinearLayout selGrid = new LinearLayout(act);
            selGrid.setOrientation(LinearLayout.HORIZONTAL);
            String[] epOpts = {
                s.t("oa.ep_local") + "127.0.0.1",
                s.t("oa.ep_lan") + lanIp,
                s.t("mesh.default_lan") + " " + store.getMeshVirtualIp()
            };
            String[] epKeys = {"http:local", "http:lan", "http:mesh"};
            selGrid.addView(pickerCell(act, p, s.t("set.oa_addr"), epLabel, 1.55f,
                anchor -> FlxDropdownPopup.show(anchor, p, epKeys, epOpts, oa.selectedEndpoint, false,
                    k -> { oa.selectedEndpoint = k; cb.onStateChanged(); })));
            selGrid.addView(FlxUiKit.vHairline(act, p));
            String[] cKeys = new String[CLIENTS.length], cNames = new String[CLIENTS.length];
            for (int i = 0; i < CLIENTS.length; i++) { cKeys[i] = CLIENTS[i][0]; cNames[i] = CLIENTS[i][1]; }
            selGrid.addView(pickerCell(act, p, s.t("oa.client_lbl"), clientName, 1.0f,
                anchor -> FlxDropdownPopup.show(anchor, p, cKeys, cNames, oa.selectedClient, true,
                    k -> { oa.selectedClient = k; cb.onStateChanged(); })));
            cfgCard.addView(selGrid);
            cfgCard.addView(FlxUiKit.hairline(act, p, 0));

            String snippet = buildSnippet(oa.selectedClient, host, port);
            LinearLayout snipWrap = new LinearLayout(act);
            snipWrap.setOrientation(LinearLayout.VERTICAL);
            snipWrap.setPadding(FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 12));

            FrameLayout codeFrame = new FrameLayout(act);
            codeFrame.setBackground(FlxUiKit.roundedRect(act, p.bgExpand, p.borderHairline, 8));
            TextView codeTv = new TextView(act);
            codeTv.setText(snippet);
            codeTv.setTextColor(p.textPrimary);
            codeTv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
            codeTv.setTypeface(Typeface.MONOSPACE);
            codeTv.setPaddingRelative(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 36), FlxUiKit.dp(act, 9));
            codeFrame.addView(codeTv);

            View copyIc = FlxUiKit.squareIconButton(act, p, FlxIcons.Kind.COPY, false, v ->
                copyText(act, snippet, s.t("common.copied") + " " + clientName));
            FrameLayout.LayoutParams cLp = new FrameLayout.LayoutParams(FlxUiKit.dp(act, 26), FlxUiKit.dp(act, 26), Gravity.END | Gravity.TOP);
            cLp.topMargin = FlxUiKit.dp(act, 6);
            cLp.setMarginEnd(FlxUiKit.dp(act, 6));
            copyIc.setLayoutParams(cLp);
            codeFrame.addView(copyIc);
            snipWrap.addView(codeFrame);

            TextView note = FlxUiKit.muted(act, p, s.t("oa.no_secret_note"), 11);
            LinearLayout.LayoutParams nLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            nLp.topMargin = FlxUiKit.dp(act, 7);
            note.setLayoutParams(nLp);
            snipWrap.addView(note);
            cfgCard.addView(snipWrap);
        }
        root.addView(cfgCard);

        // Section 3: URL Schemes & Shortcuts
        root.addView(HomeTabView.sectionHeader(act, p, s.t("oa.shortcuts_sec")));
        LinearLayout scCard = FlxUiKit.mobCard(act, p);
        String[][] schemes = {
            {"flx://proxy/toggle", s.t("oa.sc_toggle")},
            {"flx://heal", s.t("oa.sc_heal")},
            {"flx://exit?strategy=fastest", s.t("oa.sc_fastest")}
        };
        for (int i = 0; i < schemes.length; i++) {
            if (i > 0) scCard.addView(FlxUiKit.hairline(act, p, 0));
            final String uri = schemes[i][0];
            LinearLayout row = new LinearLayout(act);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setPaddingRelative(FlxUiKit.dp(act, 14), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 12), FlxUiKit.dp(act, 9));
            LinearLayout col = new LinearLayout(act);
            col.setOrientation(LinearLayout.VERTICAL);
            col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            TextView uTv = FlxUiKit.label(act, p, uri, 12, false);
            uTv.setTypeface(Typeface.MONOSPACE);
            col.addView(uTv);
            col.addView(FlxUiKit.muted(act, p, schemes[i][1], 11));
            row.addView(col);
            row.addView(FlxNavHeader.chipBtn(act, p, s.t("common.copy"), v -> copyText(act, uri, s.t("common.copied") + " " + uri)));
            scCard.addView(row);
        }
        root.addView(scCard);
        return root;
    }

    private static View pickerCell(Activity act, FlxPalette p, String label, String val, float weight, View.OnClickListener onClick) {
        LinearLayout cell = new LinearLayout(act);
        cell.setOrientation(LinearLayout.VERTICAL);
        cell.setPadding(FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 9), FlxUiKit.dp(act, 10), FlxUiKit.dp(act, 9));
        cell.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, weight));
        cell.addView(FlxUiKit.muted(act, p, label, 11));
        LinearLayout btn = FlxDropdownPopup.caretButton(act, p, val, 11, true, onClick);
        btn.setMinimumHeight(FlxUiKit.dp(act, 30));
        btn.getChildAt(0).setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        bLp.topMargin = FlxUiKit.dp(act, 5);
        btn.setLayoutParams(bLp);
        cell.addView(btn);
        return cell;
    }

    private static String findClientName(String key) {
        for (String[] c : CLIENTS) if (c[0].equals(key)) return c[1];
        return "JSON";
    }

    private static String buildSnippet(String client, String host, int port) {
        String url = "http://" + host + ":" + port + "/mcp";
        if ("orca".equals(client)) return "orca bot tools add \"" + url + "\"";
        if ("gemini".equals(client)) return "gemini mcp add --transport http flx-android " + url;
        return "{\n  \"mcpServers\": {\n    \"flx-android\": {\n      \"url\": \"" + url + "\"\n    }\n  }\n}";
    }

    private static void copyText(Context ctx, String text, String toast) {
        ClipboardManager cm = (ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-mcp", text));
        FlxToast.show(ctx, toast);
    }
}
