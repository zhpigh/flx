// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.view.View;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxRulesAuditStore;
import dev.flx.android.model.FlxStateStore;
import dev.flx.android.model.FlxV1Models.V1RuntimeState;
import java.util.List;
import java.util.concurrent.ExecutorService;
import android.os.Handler;

/**
 * Extracted Subscription & Node `⋯` action menus (`AND-12`) to keep `FlxMainActivity <= 400` lines.
 */
final class FlxMainUiWiring {
    private FlxMainUiWiring() { }

    static void showSubMenu(
        Activity act, View anchor, FlxPalette p, FlxStrings s,
        FlxStateStore store, FlxRulesAuditStore rulesStore, V1RuntimeState v1,
        String groupKey, ExecutorService io, Handler main, Runnable onPingAll, Runnable refresh
    ) {
        FlxDropdownPopup.showActions(anchor, p,
            new String[]{
                s.t("nodes.set_exit"), s.t("nodes.ping_all"), s.t("nodes.refresh_all"),
                s.t("nodes.edit_sub"), s.t("nodes.copy_domain"), s.t("common.delete")
            },
            new boolean[]{false, false, false, false, false, true},
            new Runnable[]{
                () -> {
                    store.setExitScope("sub:" + groupKey);
                    store.setAutoSelectExit(true);
                    if ("manual".equals(store.getExitStrategy())) store.setExitStrategy("fastest");
                    refresh.run();
                },
                onPingAll,
                () -> FlxActivityActions.refreshSubscriptionGroup(act, store, rulesStore, v1, s, groupKey, io, main, refresh),
                () -> FlxNodeEditSheets.showEditSubSheet(act, p, s, store, v1, groupKey, refresh),
                () -> {
                    String host = findGroupHost(store, groupKey);
                    copyText(act, host, s.t("common.copied") + " " + host);
                },
                () -> { store.removeGroup(groupKey); refresh.run(); }
            });
    }

    static void showNodeMenu(
        Activity act, View anchor, FlxPalette p, FlxStrings s,
        FlxStateStore store, FlxNode node, ExecutorService io, Handler main,
        Runnable onSelect, Runnable onRemove, Runnable refresh
    ) {
        FlxDropdownPopup.showActions(anchor, p,
            new String[]{
                s.t("nodes.set_exit"), s.t("nodes.test_single"),
                s.t("nodes.edit_node"), s.t("nodes.copy_link"), s.t("nodes.remove")
            },
            new boolean[]{false, false, false, false, true},
            new Runnable[]{
                onSelect,
                () -> FlxActivityActions.pingSingleNode(store, node.id, io, main, refresh),
                () -> FlxNodeEditSheets.showEditNodeSheet(act, p, s, store, node, refresh),
                () -> {
                    String link = (node.rawUri != null && !node.rawUri.isEmpty())
                        ? node.rawUri : (node.protocol + "://" + node.server + ":" + node.port);
                    copyText(act, link, s.t("common.copied"));
                },
                onRemove
            });
    }

    private static String findGroupHost(FlxStateStore store, String groupKey) {
        List<String> subs = store.getSubscriptions();
        if (!subs.isEmpty()) return subs.get(0);
        for (FlxNode n : store.getNodes()) {
            String g = (n.group == null || n.group.isEmpty()) ? "Default" : n.group;
            if (g.equals(groupKey)) return n.server;
        }
        return groupKey;
    }

    private static void copyText(Context ctx, String text, String toast) {
        ClipboardManager cm = (ClipboardManager) ctx.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("flx-copy", text));
        FlxToast.show(ctx, toast);
    }
}
