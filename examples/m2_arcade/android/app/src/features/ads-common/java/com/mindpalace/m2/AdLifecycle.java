package com.mindpalace.m2;

import android.util.Log;
import java.util.LinkedHashMap;
import java.util.Map;
import org.json.JSONObject;

/** UI-thread operation ledger: one completion per accepted load/show. No SDK dependency. */
final class AdLifecycle {
    private final EngineShim shim;
    private final Map<String, String> loads = new LinkedHashMap<>();
    private String showingKind;
    private String showingPlacement;
    private boolean shown;
    private boolean rewarded;

    AdLifecycle(EngineShim shim) {
        this.shim = shim;
    }

    static String text(String value, String fallback) {
        return value == null || value.trim().isEmpty() ? fallback : value;
    }

    boolean beginLoad(String kind, String placement) {
        if (placement == null || placement.trim().isEmpty()) {
            send("load_error", kind, placement, "invalid_placement", 0); return false;
        }
        if (loads.containsKey(kind)) {
            send("load_error", kind, placement, "load_in_progress", 0); return false;
        }
        loads.put(kind, placement);
        return true;
    }

    boolean beginShow(String kind, String placement, boolean available) {
        if (!available || showingKind != null || placement == null || placement.trim().isEmpty()) {
            send("show_error", kind, placement, "not_ready", 0); return false;
        }
        showingKind = kind;
        showingPlacement = placement;
        shown = false;
        rewarded = false;
        return true;
    }

    void cancelLoads(String reason) {
        for (Map.Entry<String, String> load : loads.entrySet())
            send("load_error", load.getKey(), load.getValue(), reason, 0);
        loads.clear();
    }

    boolean cancelLoad(String kind, String reason) {
        String placement = loads.remove(kind);
        if (placement == null) return false;
        send("load_error", kind, placement, reason, 0);
        return true;
    }

    void finishShow(String reason) {
        if (showingKind != null) event("show_error", showingKind, showingPlacement, reason, 0);
        showingKind = null;
        showingPlacement = null;
    }

    boolean reward(String kind, String placement) {
        if (!kind.equals(showingKind) || !placement.equals(showingPlacement) || rewarded) return false;
        rewarded = true;
        return true;
    }

    void event(String event, String kind, String placement, String detail, int height) {
        if ("loaded".equals(event) || "load_error".equals(event)) {
            String expected = loads.remove(kind);
            if (expected == null) return;
            String actual = text(placement, "default");
            if (!actual.equals(expected)) {
                Log.w("MindPalace", "ad load completion placement mismatch for " + kind
                        + ": expected=" + expected + " actual=" + actual);
                send("load_error", kind, expected, "placement_mismatch", 0);
                return;
            }
        }
        if (!"banner".equals(kind) && !"native".equals(kind) && ("shown".equals(event) || "closed".equals(event)
                || "dismissed".equals(event) || "show_error".equals(event))) {
            if (!kind.equals(showingKind) || !text(placement, "default").equals(showingPlacement)) return;
            if ("shown".equals(event)) {
                if (shown) return;
                shown = true;
            } else {
                showingKind = null;
                showingPlacement = null;
            }
        }
        send(event, kind, placement, detail, height);
    }

    private void send(String event, String kind, String placement, String detail, int height) {
        try {
            if ("dismissed".equals(event)) event = "closed";
            JSONObject json = new JSONObject().put("event", event).put("kind", kind)
                    .put("placement", text(placement, "default")).put("height_px", height);
            if (event.endsWith("_error") || "failed".equals(event)) {
                detail = text(detail, "unknown");
                json.put("reason", detail);
            }
            if (detail != null) json.put("detail", detail);
            shim.emitEvent("banner".equals(kind) ? EventIds.BANNER_EVENT : EventIds.AD_EVENT, json.toString());
        } catch (Exception err) {
            Log.w("MindPalace", "ad event JSON encoding failed: " + err.getMessage());
        }
    }
}
