// SPDX-License-Identifier: Apache-2.0

package dev.flx.tv;

import android.app.Activity;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.EnumMap;
import java.util.Map;

/**
 * Native Leanback Android TV Activity for `dev.flx.tv`.
 * Implements 10-foot overscan-safe layout (5% safe margin), tonal dark hierarchy
 * (`#111316 -> #1C1F26 -> #272B35`), 3dp `#58A6FF` D-Pad focus ring, pure 2-mode
 * `Rule | Global` switch, 1-click tunnel toggle, and permanent 1-device-1-code pairing.
 */
public final class FlxAndroidTvActivity extends Activity {
    private static final int COLOR_CANVAS = Color.parseColor("#111316");
    private static final int COLOR_ELEVATED = Color.parseColor("#1C1F26");
    private static final int COLOR_RAISED = Color.parseColor("#272B35");
    private static final int COLOR_ACCENT = Color.parseColor("#58A6FF");
    private static final int COLOR_SUCCESS = Color.parseColor("#3FB950");
    private static final int COLOR_TEXT_PRIMARY = Color.parseColor("#F0F6FC");
    private static final int COLOR_TEXT_SECONDARY = Color.parseColor("#8B949E");

    private final FlxTvState state = new FlxTvState();
    private final Map<FlxTvState.FocusSlot, View> slotViews = new EnumMap<>(FlxTvState.FocusSlot.class);

    private TextView powerTitle;
    private TextView powerSubtitle;
    private TextView ruleBtn;
    private TextView globalBtn;
    private TextView exitValue;
    private TextView meshValue;
    private TextView pairCodeText;
    private TextView pairUriText;
    private TextView footerStatus;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(buildRootLayout());
        renderState();
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        switch (keyCode) {
            case KeyEvent.KEYCODE_DPAD_UP:
                state.moveFocusUp();
                renderState();
                return true;
            case KeyEvent.KEYCODE_DPAD_DOWN:
                state.moveFocusDown();
                renderState();
                return true;
            case KeyEvent.KEYCODE_DPAD_LEFT:
                state.moveFocusLeft();
                renderState();
                return true;
            case KeyEvent.KEYCODE_DPAD_RIGHT:
                state.moveFocusRight();
                renderState();
                return true;
            case KeyEvent.KEYCODE_DPAD_CENTER:
            case KeyEvent.KEYCODE_ENTER:
                state.activateFocusedSlot();
                renderState();
                return true;
            case KeyEvent.KEYCODE_MENU:
                state.toggleMenu();
                renderState();
                return true;
            default:
                return super.onKeyDown(keyCode, event);
        }
    }

    private View buildRootLayout() {
        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(COLOR_CANVAS);
        scroll.setFillViewport(true);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(96), dp(54), dp(96), dp(54));
        root.setBackgroundColor(COLOR_CANVAS);

        TextView header = new TextView(this);
        header.setText("flx TV");
        header.setTextColor(COLOR_TEXT_PRIMARY);
        header.setTextSize(TypedValue.COMPLEX_UNIT_SP, 28);
        header.setTypeface(Typeface.DEFAULT_BOLD);
        root.addView(header);

        TextView subtitle = new TextView(this);
        subtitle.setText("Leanback Sovereign Tunnel · D-Pad Ready");
        subtitle.setTextColor(COLOR_TEXT_SECONDARY);
        subtitle.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15);
        subtitle.setPadding(0, dp(4), 0, dp(20));
        root.addView(subtitle);

        // 1. Power Toggle Card
        LinearLayout powerCard = createCard(FlxTvState.FocusSlot.POWER_TOGGLE);
        powerTitle = createTitleText(22);
        powerSubtitle = createSecondaryText(14);
        powerCard.addView(powerTitle);
        powerCard.addView(powerSubtitle);
        root.addView(powerCard, cardLayoutParams(14));

        // 2. Pure 2-Mode Bar (Rule | Global)
        LinearLayout modeRow = new LinearLayout(this);
        modeRow.setOrientation(LinearLayout.HORIZONTAL);
        ruleBtn = createModePill(FlxTvState.FocusSlot.MODE_RULE, getString(R.string.mode_rule));
        globalBtn = createModePill(FlxTvState.FocusSlot.MODE_GLOBAL, getString(R.string.mode_global));
        LinearLayout.LayoutParams halfLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        halfLp.rightMargin = dp(12);
        modeRow.addView(ruleBtn, halfLp);
        LinearLayout.LayoutParams halfRightLp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        modeRow.addView(globalBtn, halfRightLp);
        root.addView(modeRow, cardLayoutParams(14));

        // 3. Auto Fastest Exit Card
        LinearLayout exitCard = createCard(FlxTvState.FocusSlot.EXIT_AUTO_FASTEST);
        TextView exitLabel = createTitleText(17);
        exitLabel.setText("Active Exit (Auto Select Fastest)");
        exitValue = createSecondaryText(14);
        exitCard.addView(exitLabel);
        exitCard.addView(exitValue);
        root.addView(exitCard, cardLayoutParams(14));

        // 4. Borrow Mesh Egress Card
        LinearLayout meshCard = createCard(FlxTvState.FocusSlot.BORROW_MESH_EGRESS);
        TextView meshLabel = createTitleText(17);
        meshLabel.setText("Borrow Mesh Egress (LAN Direct)");
        meshValue = createSecondaryText(14);
        meshCard.addView(meshLabel);
        meshCard.addView(meshValue);
        root.addView(meshCard, cardLayoutParams(14));

        // 5. Permanent 1-Device-1-Code Pairing Card
        LinearLayout pairCard = createCard(FlxTvState.FocusSlot.PERMANENT_PAIR_CODE);
        TextView pairLabel = createTitleText(17);
        pairLabel.setText(getString(R.string.pair_section_title));
        pairCodeText = createTitleText(26);
        pairCodeText.setTextColor(COLOR_ACCENT);
        pairUriText = createSecondaryText(13);
        pairCard.addView(pairLabel);
        pairCard.addView(pairCodeText);
        pairCard.addView(pairUriText);
        root.addView(pairCard, cardLayoutParams(14));

        footerStatus = createSecondaryText(13);
        footerStatus.setPadding(0, dp(8), 0, 0);
        root.addView(footerStatus);

        scroll.addView(root);
        return scroll;
    }

    private LinearLayout createCard(final FlxTvState.FocusSlot slot) {
        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setPadding(dp(22), dp(18), dp(22), dp(18));
        card.setFocusable(true);
        card.setClickable(true);
        card.setOnClickListener(v -> {
            state.setFocusedSlot(slot);
            state.activateFocusedSlot();
            renderState();
        });
        slotViews.put(slot, card);
        return card;
    }

    private TextView createModePill(final FlxTvState.FocusSlot slot, String label) {
        TextView tv = new TextView(this);
        tv.setText(label);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 17);
        tv.setTypeface(Typeface.DEFAULT_BOLD);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(dp(20), dp(16), dp(20), dp(16));
        tv.setFocusable(true);
        tv.setClickable(true);
        tv.setOnClickListener(v -> {
            state.setFocusedSlot(slot);
            state.activateFocusedSlot();
            renderState();
        });
        slotViews.put(slot, tv);
        return tv;
    }

    private void renderState() {
        powerTitle.setText(state.isConnected() ? getString(R.string.status_connected) : getString(R.string.status_disconnected));
        powerTitle.setTextColor(state.isConnected() ? COLOR_SUCCESS : COLOR_TEXT_PRIMARY);
        powerSubtitle.setText(state.isConnected()
            ? "Press OK to pause tunnel · Mode: " + state.getMode()
            : "Press OK to start flx sovereign tunnel");

        exitValue.setText(state.getActiveExitSummary());
        meshValue.setText(state.isMeshPeerConnected()
            ? "Peer: " + state.getMeshPeerName() + " (Connected · Press OK to borrow)"
            : "No connected LAN Mesh peer");
        pairCodeText.setText(state.getPermanentShortCode());
        pairUriText.setText(state.getPermanentPairUri() + " · Press OK to regenerate code");
        footerStatus.setText("Engine: " + state.getRuntimeBackend()
            + " · Focus: " + state.getFocusedSlot().name()
            + (state.isMenuOpen() ? " · [Actions Menu Open]" : ""));

        for (Map.Entry<FlxTvState.FocusSlot, View> e : slotViews.entrySet()) {
            FlxTvState.FocusSlot slot = e.getKey();
            boolean focused = (slot == state.getFocusedSlot());
            boolean activeModePill = (slot == FlxTvState.FocusSlot.MODE_RULE && FlxTvState.MODE_RULE.equals(state.getMode()))
                || (slot == FlxTvState.FocusSlot.MODE_GLOBAL && FlxTvState.MODE_GLOBAL.equals(state.getMode()));
            int fill = activeModePill ? COLOR_RAISED : COLOR_ELEVATED;
            e.getValue().setBackground(roundedSurface(fill, focused));
            if (e.getValue() instanceof TextView) {
                ((TextView) e.getValue()).setTextColor(activeModePill ? COLOR_ACCENT : COLOR_TEXT_PRIMARY);
            }
        }
    }

    private GradientDrawable roundedSurface(int fillColor, boolean focused) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fillColor);
        d.setCornerRadius(dp(12));
        if (focused) {
            d.setStroke(dp(3), COLOR_ACCENT);
        }
        return d;
    }

    private TextView createTitleText(int sp) {
        TextView tv = new TextView(this);
        tv.setTextColor(COLOR_TEXT_PRIMARY);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp);
        tv.setTypeface(Typeface.DEFAULT_BOLD);
        return tv;
    }

    private TextView createSecondaryText(int sp) {
        TextView tv = new TextView(this);
        tv.setTextColor(COLOR_TEXT_SECONDARY);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp);
        tv.setPadding(0, dp(4), 0, 0);
        return tv;
    }

    private LinearLayout.LayoutParams cardLayoutParams(int bottomDp) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp.bottomMargin = dp(bottomDp);
        return lp;
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
