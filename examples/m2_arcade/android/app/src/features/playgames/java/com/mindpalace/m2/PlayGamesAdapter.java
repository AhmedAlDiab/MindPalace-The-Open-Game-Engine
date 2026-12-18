package com.mindpalace.m2;

import android.app.Activity;
import android.content.Intent;

import com.google.android.gms.games.AchievementsClient;
import com.google.android.gms.games.AuthenticationResult;
import com.google.android.gms.games.EventsClient;
import com.google.android.gms.games.LeaderboardsClient;
import com.google.android.gms.games.PlayGames;
import com.google.android.gms.games.Player;
import com.google.android.gms.games.snapshot.Snapshot;
import com.google.android.gms.games.snapshot.SnapshotMetadataChange;
import com.google.android.gms.games.SnapshotsClient;
import com.google.android.gms.tasks.Task;

import org.json.JSONException;
import org.json.JSONObject;

/**
 * Play Games Services v2 adapter (play-services-games-v2 22.1.0). Compiled
 * only when the {@code play-games} feature is on; Gradle adds the SDK with
 * this source set. In v2 the clients live directly in
 * {@code com.google.android.gms.games} and are obtained via {@link PlayGames};
 * the "immediate" Task-returning variants are used so every outcome reaches
 * Rust as {@code GPGS_AUTH_RESULT} / {@code GPGS_OP_RESULT} JSON events.
 */
public final class PlayGamesAdapter implements GamesBridge {
    private final Activity activity;
    private final EngineShim shim;
    private volatile boolean destroyed;

    public PlayGamesAdapter(Activity activity, EngineShim shim) {
        this.activity = activity;
        this.shim = shim;
    }

    @Override
    public void destroy() {
        destroyed = true;
    }

    @Override
    public void signIn() {
        if (destroyed) return;
        PlayGames.getGamesSignInClient(activity).signIn()
                .addOnCompleteListener(task -> {
                    if (destroyed) return;
                    try {
                        boolean signedIn = task.isSuccessful()
                                && task.getResult() != null
                                && task.getResult().isAuthenticated();
                        JSONObject json = new JSONObject()
                                .put("signedIn", signedIn);
                        if (!task.isSuccessful() || task.isCanceled()) {
                            json.put("error", taskError(task));
                        } else if (!signedIn) {
                            json.put("error", "not_authenticated");
                        }
                        if (!signedIn) {
                            shim.emitEvent(EventIds.GPGS_AUTH_RESULT, json.toString());
                            return;
                        }
                        // Additive player info when available (M8); older
                        // Rust decoders ignore the extra fields.
                        PlayGames.getPlayersClient(activity).getCurrentPlayer()
                                .addOnCompleteListener(playerTask -> {
                                    if (destroyed) return;
                                    try {
                                        Player player = playerTask.isSuccessful()
                                                ? playerTask.getResult() : null;
                                        if (player != null) {
                                            json.put("playerId", player.getPlayerId());
                                            json.put("displayName", player.getDisplayName());
                                        }
                                    } catch (Exception ignored) {
                                        // Player info is best-effort only.
                                    }
                                    shim.emitEvent(EventIds.GPGS_AUTH_RESULT, json.toString());
                                });
                    } catch (Exception error) {
                        shim.emitEvent(EventIds.GPGS_AUTH_RESULT,
                                "{\"signedIn\":false,\"error\":\"auth_exception\"}");
                    }
                });
    }

    @Override
    public void unlockAchievement(String id) {
        if (destroyed) return;
        achievementsClient().unlockImmediate(id)
                .addOnCompleteListener(task -> emitOp("unlockAchievement", id, task));
    }

    @Override
    public void incrementAchievement(String id, int steps) {
        if (destroyed) return;
        if (steps <= 0) {
            emitOpResult("incrementAchievement", id + ":" + steps, false, "invalid_steps");
            return;
        }
        achievementsClient().incrementImmediate(id, steps)
                .addOnCompleteListener(task -> emitOp("incrementAchievement", id + ":" + steps, task));
    }

    @Override
    public void showAchievements() {
        if (destroyed) return;
        achievementsClient().getAchievementsIntent()
                .addOnCompleteListener(task -> launchIntent("showAchievements", null, task));
    }

    @Override
    public void submitScore(String leaderboardId, long score) {
        if (destroyed) return;
        leaderboardsClient().submitScoreImmediate(leaderboardId, score)
                .addOnCompleteListener(task -> emitOp("submitScore", leaderboardId + ":" + score, task));
    }

    @Override
    public void showLeaderboard(String leaderboardId) {
        if (destroyed) return;
        Task<Intent> task = leaderboardId == null || leaderboardId.isEmpty()
                ? leaderboardsClient().getAllLeaderboardsIntent()
                : leaderboardsClient().getLeaderboardIntent(leaderboardId);
        task.addOnCompleteListener(t -> launchIntent("showLeaderboard", leaderboardId, t));
    }

    @Override
    public void submitEvent(String eventId, long amount) {
        if (destroyed) return;
        // EventsClient.increment is fire-and-forget in v2; report it as
        // dispatched so the engine still sees the GPGS_OP_RESULT round trip.
        int increment = (int) Math.max(0L, Math.min(amount, Integer.MAX_VALUE));
        eventsClient().increment(eventId, increment);
        try {
            shim.emitEvent(EventIds.GPGS_OP_RESULT,
                    new JSONObject()
                            .put("op", "submitEvent")
                            .put("ok", true)
                            .put("target", eventId + ":" + increment)
                            .toString());
        } catch (JSONException ignored) {
            // Never let a logging failure kill the callback thread.
        }
    }

    @Override
    public void snapshotOpen(String name, boolean create) {
        if (destroyed) return;
        snapshot("snapshot_open", name, create, null, null);
    }

    @Override
    public void snapshotRead(String name) {
        snapshot("snapshot_read", name, false, null, null);
    }

    @Override
    public void snapshotCommit(String name, byte[] value, String policy) {
        if (destroyed) return;
        if (value == null) {
            emitOpResult("snapshot_commit", name, false, "invalid_value");
            return;
        }
        String rejection = "manual".equals(policy) ? "manual_conflict_resolution_unsupported"
                : policy != null && !"most_recently_modified".equals(policy)
                    && !"longest_playtime".equals(policy) ? "unknown_conflict_policy" : null;
        if (rejection != null) {
            try {
                emitSnapshot(new JSONObject().put("op", "snapshot_commit").put("name", name)
                        .put("ok", false).put("error", rejection));
            } catch (JSONException ignored) { }
            return;
        }
        snapshot("snapshot_commit", name, true, value, policy);
    }

    private static void closeQuietly(SnapshotsClient client, Snapshot snapshot) {
        if (snapshot == null) return;
        try {
            client.discardAndClose(snapshot);
        } catch (RuntimeException ignored) {
            // Cleanup must not replace the operation result.
        }
    }

    private void snapshot(String op, String name, boolean create, byte[] value, String policy) {
        if (destroyed) return;
        SnapshotsClient client = PlayGames.getSnapshotsClient(activity);
        client.open(name, create, resolutionPolicy(policy)).addOnCompleteListener(task -> {
            Snapshot owned = snapshotOf(task);
            Snapshot other = null;
            JSONObject json = null;
            try {
                boolean conflict = task.isSuccessful() && task.getResult() != null && task.getResult().isConflict();
                if (conflict && task.getResult().getConflict() != null) {
                    owned = task.getResult().getConflict().getSnapshot();
                    other = task.getResult().getConflict().getConflictingSnapshot();
                }
                if (destroyed) return;
                json = snapshotJson(op, name, task);
                if (json == null) return;
                if (conflict) {
                    json.put("ok", false).put("conflict", true);
                } else if (owned == null) {
                    if (task.isSuccessful()) json.put("ok", false).put("error", "no snapshot");
                } else if ("snapshot_open".equals(op)) {
                    json.put("ok", true);
                } else if ("snapshot_read".equals(op)) {
                    byte[] raw = owned.getSnapshotContents().readFully();
                    if (raw == null || raw.length * 2L + 128L > EngineShim.MAX_JNI_PAYLOAD) {
                        json.put("ok", false).put("error", "payload_too_large");
                    } else {
                        json.put("ok", true).put("hex", toHex(raw));
                    }
                } else {
                    if (!owned.getSnapshotContents().writeBytes(value)) throw new IllegalStateException("write failed");
                    SnapshotMetadataChange metadata = new SnapshotMetadataChange.Builder().setDescription(name).build();
                    Task<?> submitted = client.commitAndClose(owned, metadata);
                    owned = null;
                    submitted.addOnCompleteListener(commit -> {
                        if (destroyed) return;
                        JSONObject result = snapshotJson("snapshot_commit", name, commit);
                        if (result == null) return;
                        try {
                            result.put("ok", commit.isSuccessful());
                        } catch (JSONException ignored) { return; }
                        emitSnapshot(result);
                    });
                    return;
                }
            } catch (Exception error) {
                try {
                    json = new JSONObject().put("op", op).put("name", name).put("ok", false)
                            .put("error", String.valueOf(error.getMessage()));
                } catch (JSONException ignored) { return; }
            } finally {
                closeQuietly(client, owned);
                if (other != owned) closeQuietly(client, other);
            }
            emitSnapshot(json);
        });
    }

    /** Null when the task failed; the error is already in the JSON. */
    private static JSONObject snapshotJson(String op, String name, Task<?> task) {
        try {
            JSONObject json = new JSONObject().put("op", op).put("name", name);
            if (!task.isSuccessful()) {
                json.put("ok", false).put("error", taskError(task));
            }
            return json;
        } catch (JSONException ignored) {
            return null;
        }
    }

    /** Conflict and null safe: a conflicted task has no data snapshot. */
    private static Snapshot snapshotOf(Task<SnapshotsClient.DataOrConflict<Snapshot>> task) {
        if (!task.isSuccessful() || task.getResult() == null || task.getResult().isConflict()) {
            return null;
        }
        return task.getResult().getData();
    }

    private static int resolutionPolicy(String policy) {
        if ("longest_playtime".equals(policy)) {
            return SnapshotsClient.RESOLUTION_POLICY_LONGEST_PLAYTIME;
        }
        return SnapshotsClient.RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED;
    }

    private void emitSnapshot(JSONObject json) {
        if (!destroyed && json != null) {
            String payload = json.toString();
            if (payload.getBytes(java.nio.charset.StandardCharsets.UTF_8).length > EngineShim.MAX_JNI_PAYLOAD) {
                json.remove("hex");
                try {
                    json.put("ok", false).put("error", "payload_too_large");
                    payload = json.toString();
                } catch (JSONException ignored) { return; }
            }
            shim.emitEvent(EventIds.GPGS_OP_RESULT, payload);
        }
    }

    private static String toHex(byte[] bytes) {
        StringBuilder out = new StringBuilder(bytes.length * 2);
        for (byte value : bytes) {
            out.append(Character.forDigit((value >> 4) & 0xF, 16));
            out.append(Character.forDigit(value & 0xF, 16));
        }
        return out.toString();
    }

    private AchievementsClient achievementsClient() {
        return PlayGames.getAchievementsClient(activity);
    }

    private LeaderboardsClient leaderboardsClient() {
        return PlayGames.getLeaderboardsClient(activity);
    }

    private EventsClient eventsClient() {
        return PlayGames.getEventsClient(activity);
    }

    private void launchIntent(String op, String target, Task<Intent> task) {
        if (destroyed) return;
        if (!task.isSuccessful()) {
            emitOp(op, target, task);
            return;
        }
        try {
            Intent intent = task.getResult();
            if (intent == null) {
                emitOpResult(op, target, false, "no intent");
                return;
            }
            if (activity.isFinishing() || activity.isDestroyed()) {
                emitOpResult(op, target, false, "activity_unavailable");
                return;
            }
            activity.startActivity(intent);
        } catch (RuntimeException error) {
            String msg = error.getMessage();
            emitOpResult(op, target, false, msg == null || msg.trim().isEmpty() ? "intent_failed" : msg);
            return;
        }
        emitOpResult(op, target, true, null);
    }

    private static String taskError(Task<?> task) {
        if (task.isCanceled()) {
            return "canceled";
        }
        Exception ex = task.getException();
        if (ex == null || ex.getMessage() == null || ex.getMessage().trim().isEmpty()) {
            return "failed";
        }
        return ex.getMessage();
    }

    private void emitOp(String op, String target, Task<?> task) {
        emitOpResult(op, target, task.isSuccessful(), task.isSuccessful() ? null : taskError(task));
    }

    private void emitOpResult(String op, String target, boolean ok, String error) {
        if (destroyed) return;
        try {
            JSONObject json = new JSONObject()
                    .put("op", op)
                    .put("ok", ok);
            if (target != null) {
                json.put("target", target);
            }
            if (error != null) {
                json.put("error", error);
            }
            shim.emitEvent(EventIds.GPGS_OP_RESULT, json.toString());
        } catch (Exception ignored) {
            // Never let a logging failure kill the callback thread.
        }
    }
}
