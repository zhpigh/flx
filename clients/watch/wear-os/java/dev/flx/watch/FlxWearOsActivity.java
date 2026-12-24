// SPDX-License-Identifier: Apache-2.0

package dev.flx.watch;

import android.app.Activity;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.util.DisplayMetrics;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/**
 * Native Wear OS circular-screen Activity (`dev.flx.watch`).
 * Provides round-watch bezel-safe padding, 1-tap circular tunnel toggle,
 * live node status pill (ISO + RTT + auto:fastest), and pure `Rule | Global` switch.
 */
public final class FlxWearOsActivity extends Activity {
    private static final int COLOR_BG = Color.parseColor("#0B0D10");
    private static final int COLOR_SURFACE = Color.parseColor("#1C1F26");
    private static final int COLOR_SUCCESS = Color.parseColor("#2EA043");
    private static final int COLOR_ACCENT = Color.parseColor("#58A6FF");
    private static final int COLOR_TEXT_PRIMARY = Color.parseColor("#F0F6FC");
    private static final int COLOR_TEXT_SECONDARY = Color.parseColor("#8B949E");

    private final FlxWearState state = new FlxWearState();

    private TextView powerCircle;
    private TextView nodeStatusPill;
    private TextView modeTogglePill;
    private TextView engineCaption;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(buildWatchLayout());
        render();
    }

    private View buildWatchLayout() {
        DisplayMetrics dm = getResources().getDisplayMetrics();
        boolean isRound = getResources().getConfiguration().isScreenRound();
        int inset = FlxWearState.computeRoundInsetPx(dm.widthPixels, isRound);

        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(COLOR_BG);
        scroll.setFillViewport(true);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER_HORIZONTAL);
        root.setBackgroundColor(COLOR_BG);
        root.setPadding(inset, inset, inset, inset);

        TextView brand = new TextView(this);
        brand.setText("flx");
        brand.setTextColor(COLOR_TEXT_SECONDARY);
        brand.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        brand.setTypeface(Typeface.DEFAULT_BOLD);
        brand.setGravity(Gravity.CENTER);
        root.addView(brand);

        // Centered circular 1-tap power toggle
        int circleSize = dp(76);
        powerCircle = new TextView(this);
        powerCircle.setGravity(Gravity.CENTER);
        powerCircle.setTextColor(COLOR_TEXT_PRIMARY);
        powerCircle.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        powerCircle.setTypeface(Typeface.DEFAULT_BOLD);
        powerCircle.setOnClickListener(v -> {
            state.toggleTunnel();
            render();
        });
        LinearLayout.LayoutParams circleLp = new LinearLayout.LayoutParams(circleSize, circleSize);
        circleLp.topMargin = dp(8);
        circleLp.bottomMargin = dp(10);
        root.addView(powerCircle, circleLp);

        // Node status pill (tap to cycle exit)
        nodeStatusPill = createPill();
        nodeStatusPill.setOnClickListener(v -> {
            state.cycleNextNode();
            render();
        });
        root.addView(nodeStatusPill, pillLayoutParams());

        // Pure 2-mode toggle pill (Rule | Global)
        modeTogglePill = createPill();
        modeTogglePill.setOnClickListener(v -> {
            state.toggleMode();
            render();
        });
        root.addView(modeTogglePill, pillLayoutParams());

        engineCaption = new TextView(this);
        engineCaption.setTextColor(COLOR_TEXT_SECONDARY);
        engineCaption.setTextSize(TypedValue.COMPLEX_UNIT_SP, 10);
        engineCaption.setGravity(Gravity.CENTER);
        engineCaption.setPadding(0, dp(6), 0, 0);
        root.addView(engineCaption);

        scroll.addView(root);
        return scroll;
    }

    private TextView createPill() {
        TextView tv = new TextView(this);
        tv.setGravity(Gravity.CENTER);
        tv.setTextColor(COLOR_TEXT_PRIMARY);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        tv.setPadding(dp(12), dp(8), dp(12), dp(8));
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(COLOR_SURFACE);
        bg.setCornerRadius(dp(18));
        tv.setBackground(bg);
        return tv;
    }

    private LinearLayout.LayoutParams pillLayoutParams() {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        );
        lp.bottomMargin = dp(8);
        return lp;
    }

    private void render() {
        boolean on = state.isConnected();
        powerCircle.setText(on ? getString(R.string.state_connected) : getString(R.string.state_offline));
        GradientDrawable circle = new GradientDrawable();
        circle.setShape(GradientDrawable.OVAL);
        circle.setColor(on ? COLOR_SUCCESS : COLOR_SURFACE);
        circle.setStroke(dp(2), on ? COLOR_SUCCESS : COLOR_ACCENT);
        powerCircle.setBackground(circle);

        nodeStatusPill.setText(state.getNodeStatusBadge());
        String modeLabel = FlxWearState.MODE_GLOBAL.equals(state.getMode())
            ? getString(R.string.mode_global)
            : getString(R.string.mode_rule);
        modeTogglePill.setText("Mode: " + modeLabel);
        engineCaption.setText(state.getRuntimeBackend());
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
