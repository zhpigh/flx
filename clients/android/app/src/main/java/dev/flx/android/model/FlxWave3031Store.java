// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import android.content.Context;
import android.content.SharedPreferences;
import dev.flx.android.model.FlxWave3031Models.ActiveExitSummary;
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import dev.flx.android.model.FlxWave3031Models.OutboundGroup;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import org.json.JSONArray;

/**
 * Dedicated SharedPreferences persistence for Wave 31 multi-circle hard isolation
 * and custom outbound groups (`circle.*` / `group.*`).
 */
public final class FlxWave3031Store {
    private static final String PREFS_NAME = "flx_android_wave3031_v1";
    private static final String KEY_CIRCLES = "circles_json";
    private static final String KEY_SELECTED_CIRCLE = "selected_circle_id";
    private static final String KEY_GROUPS = "outbound_groups_json";

    private final SharedPreferences prefs;

    public FlxWave3031Store(Context context) {
        this.prefs = context.getApplicationContext().getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE);
        ensurePersonalCircle();
    }

    private void ensurePersonalCircle() {
        List<CircleItem> existing = getCircles();
        if (existing.isEmpty()) {
            List<CircleItem> init = new ArrayList<>();
            init.add(CircleItem.createDefaultPersonal());
            saveCircles(init);
            setSelectedCircleId(FlxWave3031Models.PERSONAL_CIRCLE_ID);
        }
    }

    public List<CircleItem> getCircles() {
        List<CircleItem> out = new ArrayList<>();
        try {
            JSONArray arr = new JSONArray(prefs.getString(KEY_CIRCLES, "[]"));
            for (int i = 0; i < arr.length(); i++) {
                out.add(CircleItem.fromJson(arr.getJSONObject(i)));
            }
        } catch (Exception ignored) { }
        return out;
    }

    public void saveCircles(List<CircleItem> circles) {
        JSONArray arr = new JSONArray();
        for (CircleItem c : circles) {
            arr.put(c.toJson());
        }
        prefs.edit().putString(KEY_CIRCLES, arr.toString()).apply();
    }

    public String getSelectedCircleId() {
        return prefs.getString(KEY_SELECTED_CIRCLE, FlxWave3031Models.PERSONAL_CIRCLE_ID);
    }

    public void setSelectedCircleId(String circleId) {
        prefs.edit().putString(KEY_SELECTED_CIRCLE, circleId == null ? FlxWave3031Models.PERSONAL_CIRCLE_ID : circleId).apply();
    }

    public CircleItem getSelectedCircle() {
        List<CircleItem> all = getCircles();
        String id = getSelectedCircleId();
        for (CircleItem c : all) {
            if (c.circleId.equals(id)) return c;
        }
        return all.isEmpty() ? CircleItem.createDefaultPersonal() : all.get(0);
    }

    public CircleItem createCircle(String displayName) {
        List<CircleItem> all = getCircles();
        Set<String> ids = new HashSet<>();
        int maxSlot = 1;
        for (CircleItem c : all) {
            ids.add(c.circleId);
            if (c.subnetSlot > maxSlot) maxSlot = c.subnetSlot;
        }
        String name = (displayName == null || displayName.trim().isEmpty()) ? ("Circle " + (all.size() + 1)) : displayName.trim();
        String slug = FlxWave3031Models.makeSlug(name, "circle", ids);
        CircleItem created = CircleItem.createIsolated(slug, name, maxSlot + 1);
        all.add(created);
        saveCircles(all);
        setSelectedCircleId(created.circleId);
        return created;
    }

    public boolean cycleCircleVpnShare(String circleId) {
        List<OutboundGroup> groups = getOutboundGroups();
        Set<String> validGroupIds = new HashSet<>();
        String fallbackGroupId = "";
        for (OutboundGroup g : groups) {
            validGroupIds.add(g.groupId);
            if (fallbackGroupId.isEmpty()) fallbackGroupId = g.groupId;
        }
        List<CircleItem> all = getCircles();
        List<CircleItem> updated = new ArrayList<>();
        boolean changed = false;
        for (CircleItem c : all) {
            if (c.circleId.equals(circleId)) {
                String nextMode;
                if (FlxWave3031Models.VPN_SHARE_DISABLED.equals(c.vpnShareMode)) {
                    nextMode = FlxWave3031Models.VPN_SHARE_EXIT_ONLY;
                } else if (FlxWave3031Models.VPN_SHARE_EXIT_ONLY.equals(c.vpnShareMode)) {
                    nextMode = FlxWave3031Models.VPN_SHARE_FULL_SUB_SYNC;
                } else {
                    nextMode = FlxWave3031Models.VPN_SHARE_DISABLED;
                }
                if (FlxWave3031Models.VPN_SHARE_DISABLED.equals(nextMode)) {
                    updated.add(c.withVpnShare(FlxWave3031Models.VPN_SHARE_DISABLED, ""));
                    changed = true;
                } else {
                    String targetGid = validGroupIds.contains(c.vpnShareTargetGroupId)
                        ? c.vpnShareTargetGroupId
                        : fallbackGroupId;
                    if (targetGid.isEmpty()) {
                        // Fail-closed: cannot enable exit_only/full_sub_sync without an existing target_group_id
                        updated.add(c.withVpnShare(FlxWave3031Models.VPN_SHARE_DISABLED, ""));
                    } else {
                        updated.add(c.withVpnShare(nextMode, targetGid));
                        changed = true;
                    }
                }
            } else {
                updated.add(c);
            }
        }
        saveCircles(updated);
        return changed;
    }

    public List<OutboundGroup> getOutboundGroups() {
        List<OutboundGroup> out = new ArrayList<>();
        try {
            JSONArray arr = new JSONArray(prefs.getString(KEY_GROUPS, "[]"));
            for (int i = 0; i < arr.length(); i++) {
                out.add(OutboundGroup.fromJson(arr.getJSONObject(i)));
            }
        } catch (Exception ignored) { }
        return out;
    }

    public void saveOutboundGroups(List<OutboundGroup> groups) {
        JSONArray arr = new JSONArray();
        for (OutboundGroup g : groups) {
            arr.put(g.toJson());
        }
        prefs.edit().putString(KEY_GROUPS, arr.toString()).apply();
    }

    public OutboundGroup upsertGroup(String name, List<String> nodeIds, String strategy, boolean strictHold) {
        List<OutboundGroup> all = getOutboundGroups();
        Set<String> ids = new HashSet<>();
        for (OutboundGroup g : all) ids.add(g.groupId);
        String cleanName = (name == null || name.trim().isEmpty()) ? ("Pool " + (all.size() + 1)) : name.trim();
        String gid = FlxWave3031Models.makeSlug(cleanName, "grp", ids);
        OutboundGroup created = new OutboundGroup(
            gid,
            cleanName,
            "named",
            true,
            nodeIds,
            strategy,
            strictHold ? FlxWave3031Models.OUTAGE_STRICT_HOLD : FlxWave3031Models.OUTAGE_FALLBACK_DEFAULT,
            new ArrayList<>()
        );
        all.add(created);
        saveOutboundGroups(all);
        return created;
    }

    public void toggleGroupEnabled(String groupId) {
        List<OutboundGroup> all = getOutboundGroups();
        List<OutboundGroup> next = new ArrayList<>();
        for (OutboundGroup g : all) {
            if (g.groupId.equals(groupId)) {
                next.add(new OutboundGroup(g.groupId, g.name, g.kind, !g.enabled, g.nodeIds, g.strategy, g.outagePolicy, g.bindings));
            } else {
                next.add(g);
            }
        }
        saveOutboundGroups(next);
    }

    public void toggleGroupStrictHold(String groupId) {
        List<OutboundGroup> all = getOutboundGroups();
        List<OutboundGroup> next = new ArrayList<>();
        for (OutboundGroup g : all) {
            if (g.groupId.equals(groupId)) {
                String nextPol = g.isStrictHold()
                    ? FlxWave3031Models.OUTAGE_FALLBACK_DEFAULT
                    : FlxWave3031Models.OUTAGE_STRICT_HOLD;
                next.add(new OutboundGroup(g.groupId, g.name, g.kind, g.enabled, g.nodeIds, g.strategy, nextPol, g.bindings));
            } else {
                next.add(g);
            }
        }
        saveOutboundGroups(next);
    }

    public void deleteGroup(String groupId) {
        List<OutboundGroup> all = getOutboundGroups();
        all.removeIf(g -> g.groupId.equals(groupId));
        saveOutboundGroups(all);
        // Referential integrity: clear VPN share on any circle bound to the deleted group
        List<CircleItem> circles = getCircles();
        List<CircleItem> nextCircles = new ArrayList<>(circles.size());
        boolean modified = false;
        for (CircleItem c : circles) {
            if (groupId != null && groupId.equals(c.vpnShareTargetGroupId)) {
                nextCircles.add(c.withVpnShare(FlxWave3031Models.VPN_SHARE_DISABLED, ""));
                modified = true;
            } else {
                nextCircles.add(c);
            }
        }
        if (modified) {
            saveCircles(nextCircles);
        }
    }

    public ActiveExitSummary getActiveExitSummary() {
        return ActiveExitSummary.compute(getOutboundGroups(), getCircles());
    }
}
