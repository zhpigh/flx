// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.Typeface;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import dev.flx.android.model.FlxFeedbackSanitizer;
import dev.flx.android.model.FlxFeedbackSanitizer.FeedbackPreview;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxWave3031Models;
import dev.flx.android.model.FlxWave3031Models.ActiveExitSummary;
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import dev.flx.android.model.FlxWave3031Models.OutboundGroup;
import dev.flx.android.model.FlxWave3031Store;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;

/**
 * Strategy B monochrome progressive-disclosure views for Wave 30 (Sovereign Feedback)
 * and Wave 31 (Multi-Circle Hard Isolation + Custom Outbound Groups).
 */
public final class FlxWave3031Views {
    public interface CircleCallbacks {
        void onSelectCircle(String circleId);
        void onCycleVpnShare(String circleId);
        void onCreateCircle(String displayName);
        void onToggleAdvancedCircle();
    }

    public interface GroupCallbacks {
        void onTogglePoolNode(String nodeId);
        void onToggleDraftStrictHold();
        void onCreateGroup(String name);
        void onToggleGroupEnabled(String groupId);
        void onToggleGroupStrictHold(String groupId);
        void onDeleteGroup(String groupId);
        void onToggleGroupBuilder();
    }

    public interface FeedbackCallbacks {
        void onToggleFeedbackPanel();
        void onSelectKind(String kind);
        void onSummaryChanged(String summary);
        void onGeneratePreview(String summary);
        void onSetConsent(boolean consented);
        void onSubmitAnonymousRelay();
        void onOpenGithubIssue();
        void onCopyMailtoBundle();
    }

    private FlxWave3031Views() { }

    public static View buildActiveExitCapsule(Context ctx, FlxPalette p, FlxStrings s, ActiveExitSummary sum) {
        LinearLayout card = FlxUiKit.card(ctx, p, 14);
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        TextView title = FlxUiKit.heading(ctx, p, s.t("w31.active_exits"), 14);
        title.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        row.addView(title);
        String badge = "G:" + sum.activeGroupCount + "  C:" + sum.borrowedCircleCount;
        row.addView(FlxUiKit.monoBadge(ctx, p, badge, p.bgSubtle, p.textPrimary));
        card.addView(row);
        return card;
    }

    public static View buildCircleCard(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxWave3031Store wStore,
        boolean showAdvanced,
        CircleCallbacks cb
    ) {
        LinearLayout card = FlxUiKit.card(ctx, p, 18);
        List<CircleItem> circles = wStore.getCircles();
        CircleItem active = wStore.getSelectedCircle();

        LinearLayout hdr = new LinearLayout(ctx);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        TextView heading = FlxUiKit.heading(ctx, p, s.t("w31.circle_title"), 16);
        heading.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        hdr.addView(heading);
        hdr.addView(FlxUiKit.monoBadge(ctx, p, active.subnetCidr, p.bgSubtle, p.textSecondary));
        card.addView(hdr);

        // Progressive disclosure: hide circle switcher when only 1 circle exists
        if (FlxWave3031Models.shouldShowCircleSwitcher(circles)) {
            LinearLayout pills = new LinearLayout(ctx);
            pills.setOrientation(LinearLayout.HORIZONTAL);
            LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            pLp.topMargin = FlxUiKit.dp(ctx, 10);
            pills.setLayoutParams(pLp);
            for (CircleItem c : circles) {
                boolean sel = c.circleId.equals(active.circleId);
                TextView pill = FlxUiKit.monoBadge(
                    ctx, p, c.displayName,
                    sel ? p.accent : p.bgSubtle,
                    sel ? p.accentContrast : p.textSecondary
                );
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                lp.rightMargin = FlxUiKit.dp(ctx, 8);
                pill.setLayoutParams(lp);
                pill.setOnClickListener(v -> cb.onSelectCircle(c.circleId));
                pills.addView(pill);
            }
            card.addView(pills);
        }

        // Per-circle VPN Share toggle row
        LinearLayout vpnRow = new LinearLayout(ctx);
        vpnRow.setOrientation(LinearLayout.HORIZONTAL);
        vpnRow.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams vLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        vLp.topMargin = FlxUiKit.dp(ctx, 10);
        vpnRow.setLayoutParams(vLp);
        TextView vpnLbl = FlxUiKit.label(
            ctx, p, s.t("w31.vpn_share") + " (" + active.dnsSuffix + ")", 13, true
        );
        vpnLbl.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        vpnRow.addView(vpnLbl);
        TextView shareBtn = FlxUiKit.secondaryButton(ctx, p, active.vpnShareMode, v -> cb.onCycleVpnShare(active.circleId));
        vpnRow.addView(shareBtn);
        card.addView(vpnRow);

        // Collapsible Advanced: Create isolated circle
        TextView advToggle = FlxUiKit.label(ctx, p, (showAdvanced ? "- " : "+ ") + s.t("w31.new_circle"), 13, true);
        LinearLayout.LayoutParams aLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        aLp.topMargin = FlxUiKit.dp(ctx, 10);
        advToggle.setLayoutParams(aLp);
        advToggle.setOnClickListener(v -> cb.onToggleAdvancedCircle());
        card.addView(advToggle);

        if (showAdvanced) {
            EditText nameIn = FlxUiKit.inputField(ctx, p, s.t("w31.circle_name_hint"), "");
            LinearLayout.LayoutParams nLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            nLp.topMargin = FlxUiKit.dp(ctx, 8);
            nLp.bottomMargin = FlxUiKit.dp(ctx, 8);
            nameIn.setLayoutParams(nLp);
            card.addView(nameIn);
            card.addView(FlxUiKit.primaryButton(ctx, p, s.t("w31.create_circle"), v ->
                cb.onCreateCircle(nameIn.getText().toString().trim())
            ));
        }
        return card;
    }

    public static View buildOutboundGroupsCard(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        FlxWave3031Store wStore,
        List<FlxNode> nodes,
        Set<String> draftPool,
        boolean draftStrictHold,
        boolean showBuilder,
        GroupCallbacks cb
    ) {
        LinearLayout card = FlxUiKit.card(ctx, p, 18);
        LinearLayout hdr = new LinearLayout(ctx);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        TextView title = FlxUiKit.heading(ctx, p, s.t("w31.groups_title"), 16);
        title.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        hdr.addView(title);
        hdr.addView(FlxUiKit.secondaryButton(ctx, p, showBuilder ? "-" : "+", v -> cb.onToggleGroupBuilder()));
        card.addView(hdr);

        List<OutboundGroup> groups = wStore.getOutboundGroups();
        for (OutboundGroup g : groups) {
            card.addView(FlxUiKit.hairline(ctx, p, 8));
            LinearLayout row = new LinearLayout(ctx);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            LinearLayout col = new LinearLayout(ctx);
            col.setOrientation(LinearLayout.VERTICAL);
            col.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
            col.addView(FlxUiKit.heading(ctx, p, g.name + " (" + g.nodeIds.size() + ")", 14));
            TextView sub = FlxUiKit.label(ctx, p, g.strategy + "  " + g.outagePolicy, 12, true);
            sub.setTypeface(Typeface.MONOSPACE);
            col.addView(sub);
            row.addView(col);
            row.addView(FlxUiKit.secondaryButton(ctx, p, g.isStrictHold() ? "HOLD" : "FALL", v -> cb.onToggleGroupStrictHold(g.groupId)));
            TextView enBtn = FlxUiKit.secondaryButton(ctx, p, g.enabled ? "ON" : "OFF", v -> cb.onToggleGroupEnabled(g.groupId));
            LinearLayout.LayoutParams eLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            eLp.setMarginStart(FlxUiKit.dp(ctx, 6));
            enBtn.setLayoutParams(eLp);
            row.addView(enBtn);
            TextView del = FlxUiKit.label(ctx, p, s.t("nodes.remove"), 12, true);
            del.setPaddingRelative(FlxUiKit.dp(ctx, 8), 0, 0, 0);
            del.setOnClickListener(v -> cb.onDeleteGroup(g.groupId));
            row.addView(del);
            card.addView(row);
        }

        if (showBuilder) {
            card.addView(FlxUiKit.hairline(ctx, p, 10));
            EditText nameIn = FlxUiKit.inputField(ctx, p, s.t("w31.group_name_hint"), "");
            card.addView(nameIn);
            for (FlxNode n : nodes) {
                boolean picked = draftPool.contains(n.id);
                TextView chip = FlxUiKit.label(ctx, p, (picked ? "[x] " : "[ ] ") + n.name + " (" + n.iso + ")", 13, !picked);
                chip.setPadding(0, FlxUiKit.dp(ctx, 6), 0, FlxUiKit.dp(ctx, 6));
                chip.setOnClickListener(v -> cb.onTogglePoolNode(n.id));
                card.addView(chip);
            }
            TextView holdToggle = FlxUiKit.label(
                ctx, p, (draftStrictHold ? "[x] " : "[ ] ") + s.t("w31.strict_hold"), 13, false
            );
            holdToggle.setPadding(0, FlxUiKit.dp(ctx, 8), 0, FlxUiKit.dp(ctx, 10));
            holdToggle.setOnClickListener(v -> cb.onToggleDraftStrictHold());
            card.addView(holdToggle);
            card.addView(FlxUiKit.primaryButton(ctx, p, s.t("w31.save_group"), v ->
                cb.onCreateGroup(nameIn.getText().toString().trim())
            ));
        }
        return card;
    }

    public static View buildFeedbackCard(
        Context ctx,
        FlxPalette p,
        FlxStrings s,
        boolean expanded,
        String selectedKind,
        String draftSummary,
        FeedbackPreview preview,
        boolean userConsented,
        String statusNote,
        FeedbackCallbacks cb
    ) {
        LinearLayout card = FlxUiKit.card(ctx, p, 18);
        LinearLayout hdr = new LinearLayout(ctx);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        TextView title = FlxUiKit.heading(ctx, p, s.t("w30.feedback_title"), 16);
        title.setLayoutParams(new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        hdr.addView(title);
        hdr.addView(FlxUiKit.secondaryButton(ctx, p, expanded ? "-" : "+", v -> cb.onToggleFeedbackPanel()));
        card.addView(hdr);

        TextView desc = FlxUiKit.label(ctx, p, s.t("w30.feedback_subtitle"), 12, true);
        LinearLayout.LayoutParams dLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        dLp.topMargin = FlxUiKit.dp(ctx, 6);
        desc.setLayoutParams(dLp);
        card.addView(desc);

        if (!expanded) {
            return card;
        }

        String[] kinds = {"bug", "feature", "friction"};
        LinearLayout kindRow = new LinearLayout(ctx);
        kindRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams kLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        kLp.topMargin = FlxUiKit.dp(ctx, 10);
        kindRow.setLayoutParams(kLp);
        for (String k : kinds) {
            boolean sel = k.equals(selectedKind);
            TextView pill = FlxUiKit.monoBadge(
                ctx, p, k.toUpperCase(),
                sel ? p.accent : p.bgSubtle,
                sel ? p.accentContrast : p.textSecondary
            );
            LinearLayout.LayoutParams pl = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            pl.rightMargin = FlxUiKit.dp(ctx, 8);
            pill.setLayoutParams(pl);
            pill.setOnClickListener(v -> cb.onSelectKind(k));
            kindRow.addView(pill);
        }
        card.addView(kindRow);

        EditText input = FlxUiKit.inputField(ctx, p, s.t("w30.summary_hint"), draftSummary);
        LinearLayout.LayoutParams inLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        );
        inLp.topMargin = FlxUiKit.dp(ctx, 10);
        inLp.bottomMargin = FlxUiKit.dp(ctx, 10);
        input.setLayoutParams(inLp);
        final String initialSummary = draftSummary == null ? "" : draftSummary;
        input.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s0, int st, int c, int a) { }
            @Override public void onTextChanged(CharSequence s0, int st, int b, int c) { }
            @Override public void afterTextChanged(Editable e) {
                String next = e == null ? "" : e.toString();
                if (!next.equals(initialSummary)) {
                    cb.onSummaryChanged(next);
                }
            }
        });
        card.addView(input);

        card.addView(FlxUiKit.secondaryButton(ctx, p, s.t("w30.generate_preview"), v ->
            cb.onGeneratePreview(input.getText().toString().trim())
        ));

        if (preview != null) {
            card.addView(FlxUiKit.hairline(ctx, p, 10));
            TextView badge = FlxUiKit.monoBadge(
                ctx, p,
                "VERIFIED  REDACTIONS:" + preview.redaction.totalRedactions + "  " + preview.relayBytes + "B",
                p.bgSubtle, p.textPrimary
            );
            card.addView(badge);

            TextView pre = FlxUiKit.label(ctx, p, preview.jsonPlaintext, 11, true);
            pre.setTypeface(Typeface.MONOSPACE);
            LinearLayout.LayoutParams prLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            prLp.topMargin = FlxUiKit.dp(ctx, 8);
            pre.setLayoutParams(prLp);
            card.addView(pre);

            CheckBox consentBox = new CheckBox(ctx);
            consentBox.setText(s.t("w30.consent_confirm"));
            consentBox.setTextColor(p.textPrimary);
            consentBox.setChecked(userConsented);
            consentBox.setOnCheckedChangeListener((btn, checked) -> cb.onSetConsent(checked));
            card.addView(consentBox);

            List<View> routes = new ArrayList<>();
            TextView relayBtn = FlxUiKit.primaryButton(ctx, p, s.t("w30.route_relay"), v -> cb.onSubmitAnonymousRelay());
            TextView ghBtn = FlxUiKit.secondaryButton(ctx, p, s.t("w30.route_github"), v -> cb.onOpenGithubIssue());
            TextView mailBtn = FlxUiKit.secondaryButton(ctx, p, s.t("w30.route_mail"), v -> cb.onCopyMailtoBundle());
            routes.add(relayBtn);
            routes.add(ghBtn);
            routes.add(mailBtn);
            boolean canSubmit = userConsented && preview.redaction.verified;
            for (View r : routes) {
                r.setEnabled(canSubmit);
                r.setAlpha(canSubmit ? 1.0f : 0.45f);
                LinearLayout.LayoutParams rl = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
                );
                rl.topMargin = FlxUiKit.dp(ctx, 8);
                r.setLayoutParams(rl);
                card.addView(r);
            }
        }

        if (statusNote != null && !statusNote.isEmpty()) {
            TextView st = FlxUiKit.label(ctx, p, statusNote, 12, false);
            st.setTypeface(Typeface.MONOSPACE);
            LinearLayout.LayoutParams stLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            );
            stLp.topMargin = FlxUiKit.dp(ctx, 8);
            st.setLayoutParams(stLp);
            card.addView(st);
        }
        return card;
    }
}
