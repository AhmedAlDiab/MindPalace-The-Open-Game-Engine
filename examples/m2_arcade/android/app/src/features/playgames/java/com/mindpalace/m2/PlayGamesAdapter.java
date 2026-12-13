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
import com.google.android.gms.games.snapshot.SnapshotContents;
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
    private volatile boolean destroyed;

    public PlayGamesAdapter(Activity activity) {
        this.activity = activity;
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
                        if (task.getException() != null) {
                            json.put("error", String.valueOf(task.getException().getMessage()));
                        }
                        if (!signedIn) {
                            EngineShim.emitEvent(EventIds.GPGS_AUTH_RESULT, json.toString());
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
                                    EngineShim.emitEvent(EventIds.GPGS_AUTH_RESULT, json.toString());
                                });
                    } catch (Exception ignored) {
                        // Never let a logging failure kill the callback thread.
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
            EngineShim.emitEvent(EventIds.GPGS_OP_RESULT,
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
        PlayGames.getSnapshotsClient(activity).open(name, create, SnapshotsClient.RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED)
                .addOnCompleteListener(task -> {
                    if (destroyed) return;
                    JSONObject json = snapshotJson("snapshot_open", name, task);
                    if (json == null) {
                        return;
                    }
                    try {
                        if (task.isSuccessful() && task.getResult() != null) {
                            if (task.getResult().isConflict()) {
                                json.put("ok", false).put("conflict", true);
                            } else {
                                Snapshot snapshot = task.getResult().getData();
                                if (snapshot != null) {
                                    // snapshotJson already set the decoder's `name` field.
                                    json.put("ok", true);
                                } else {
                                    json.put("ok", false).put("error", "no snapshot");
                                }
                            }
                        }
                    } catch (JSONException ignored) {
                        // JSONObject only holds strings and booleans here.
                    }
                    emitSnapshot(json);
                });
    }

    @Override
    public void snapshotRead(String name) {
        if (destroyed) return;
        PlayGames.getSnapshotsClient(activity).open(name, false, SnapshotsClient.RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED)
                .addOnCompleteListener(task -> {
                    if (destroyed) return;
                    JSONObject json = snapshotJson("snapshot_read", name, task);
                    if (json == null) {
                        return;
                    }
                    try {
                        Snapshot snapshot = snapshotOf(task);
                        SnapshotContents contents = snapshot == null ? null : snapshot.getSnapshotContents();
                        if (contents == null) {
                            json.put("ok", false).put("error", task.isSuccessful()
                                    ? "no snapshot" : "open failed");
                        } else {
                            json.put("ok", true).put("hex", toHex(contents.readFully()));
                        }
                    } catch (Exception error) {
                        try {
                            json.put("ok", false).put("error", String.valueOf(error.getMessage()));
                        } catch (JSONException ignored) {
                            // Nothing else can fail on this path.
                        }
                    }
                    emitSnapshot(json);
                });
    }

    @Override
    public void snapshotCommit(String name, byte[] value, String policy) {
        if (destroyed) return;
        PlayGames.getSnapshotsClient(activity).open(name, true, resolutionPolicy(policy))
                .addOnCompleteListener(task -> {
                    if (destroyed) return;
                    JSONObject json = snapshotJson("snapshot_commit", name, task);
                    if (json == null) {
                        return;
                    }
                    try {
                        Snapshot snapshot = snapshotOf(task);
                        SnapshotContents contents = snapshot == null ? null : snapshot.getSnapshotContents();
                        if (contents == null) {
                            json.put("ok", false).put("error", "no snapshot");
                            emitSnapshot(json);
                            return;
                        }
                        contents.writeBytes(value);
                        SnapshotMetadataChange metadata = new SnapshotMetadataChange.Builder()
                                .setDescription(name)
                                .build();
                        PlayGames.getSnapshotsClient(activity)
                                .commitAndClose(snapshot, metadata)
                                .addOnCompleteListener(commit -> {
                                    if (!destroyed) emitOp("snapshot_commit", name, commit);
                                });
                    } catch (Exception error) {
                        try {
                            json.put("ok", false).put("error", String.valueOf(error.getMessage()));
                        } catch (JSONException ignored) {
                            // Nothing else can fail on this path.
                        }
                        emitSnapshot(json);
                    }
                });
    }

    /** Null when the task failed; the error is already in the JSON. */
    private static JSONObject snapshotJson(String op, String name, Task<?> task) {
        try {
            JSONObject json = new JSONObject().put("op", op).put("name", name);
            if (!task.isSuccessful()) {
                json.put("ok", false).put("error", task.getException() == null
                        ? "failed" : String.valueOf(task.getException().getMessage()));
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
        if ("manual".equals(policy)) {
            return SnapshotsClient.RESOLUTION_POLICY_MANUAL;
        }
        return SnapshotsClient.RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED;
    }

    private void emitSnapshot(JSONObject json) {
        if (!destroyed && json != null) {
            EngineShim.emitEvent(EventIds.GPGS_OP_RESULT, json.toString());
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
            activity.startActivity(intent);
        } catch (RuntimeException error) {
            emitOpResult(op, target, false, String.valueOf(error.getMessage()));
            return;
        }
        emitOpResult(op, target, true, null);
    }

    private void emitOp(String op, String target, Task<?> task) {
        emitOpResult(op, target, task.isSuccessful(), task.getException() == null
                ? null : String.valueOf(task.getException().getMessage()));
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
            EngineShim.emitEvent(EventIds.GPGS_OP_RESULT, json.toString());
        } catch (Exception ignored) {
            // Never let a logging failure kill the callback thread.
        }
    }
}
