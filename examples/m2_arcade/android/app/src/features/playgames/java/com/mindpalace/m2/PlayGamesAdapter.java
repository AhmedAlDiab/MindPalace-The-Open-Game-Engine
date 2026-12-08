package com.mindpalace.m2;

import android.app.Activity;
import android.content.Intent;

import com.google.android.gms.games.AchievementsClient;
import com.google.android.gms.games.AuthenticationResult;
import com.google.android.gms.games.EventsClient;
import com.google.android.gms.games.LeaderboardsClient;
import com.google.android.gms.games.PlayGames;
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

    public PlayGamesAdapter(Activity activity) {
        this.activity = activity;
    }

    @Override
    public void signIn() {
        PlayGames.getGamesSignInClient(activity).signIn()
                .addOnCompleteListener(task -> {
                    try {
                        boolean signedIn = task.isSuccessful()
                                && task.getResult() != null
                                && task.getResult().isAuthenticated();
                        JSONObject json = new JSONObject()
                                .put("signedIn", signedIn);
                        if (task.getException() != null) {
                            json.put("error", String.valueOf(task.getException().getMessage()));
                        }
                        EngineShim.emitEvent(EventIds.GPGS_AUTH_RESULT, json.toString());
                    } catch (Exception ignored) {
                        // Never let a logging failure kill the callback thread.
                    }
                });
    }

    @Override
    public void unlockAchievement(String id) {
        achievementsClient().unlockImmediate(id)
                .addOnCompleteListener(task -> emitOp("unlockAchievement", id, task));
    }

    @Override
    public void incrementAchievement(String id, int steps) {
        achievementsClient().incrementImmediate(id, steps)
                .addOnCompleteListener(task -> emitOp("incrementAchievement", id + ":" + steps, task));
    }

    @Override
    public void showAchievements() {
        achievementsClient().getAchievementsIntent()
                .addOnCompleteListener(task -> {
                    launchIntent("showAchievements", task);
                    emitOp("showAchievements", null, task);
                });
    }

    @Override
    public void submitScore(String leaderboardId, long score) {
        leaderboardsClient().submitScoreImmediate(leaderboardId, score)
                .addOnCompleteListener(task -> emitOp("submitScore", leaderboardId + ":" + score, task));
    }

    @Override
    public void showLeaderboard(String leaderboardId) {
        Task<Intent> task = leaderboardId == null || leaderboardId.isEmpty()
                ? leaderboardsClient().getAllLeaderboardsIntent()
                : leaderboardsClient().getLeaderboardIntent(leaderboardId);
        task.addOnCompleteListener(t -> {
            launchIntent("showLeaderboard", t);
            emitOp("showLeaderboard", leaderboardId, t);
        });
    }

    @Override
    public void submitEvent(String eventId, long amount) {
        // EventsClient.increment is fire-and-forget in v2; report it as
        // dispatched so the engine still sees the GPGS_OP_RESULT round trip.
        eventsClient().increment(eventId, (int) amount);
        try {
            EngineShim.emitEvent(EventIds.GPGS_OP_RESULT,
                    new JSONObject()
                            .put("op", "submitEvent")
                            .put("ok", true)
                            .put("target", eventId + ":" + amount)
                            .toString());
        } catch (JSONException ignored) {
            // Never let a logging failure kill the callback thread.
        }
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

    private void launchIntent(String op, Task<Intent> task) {
        if (task.isSuccessful() && task.getResult() != null) {
            try {
                activity.startActivity(task.getResult());
            } catch (Exception ignored) {
                // Activity may be finishing; the op result still reports the SDK outcome.
            }
        }
    }

    private static void emitOp(String op, String target, Task<?> task) {
        try {
            JSONObject json = new JSONObject()
                    .put("op", op)
                    .put("ok", task.isSuccessful());
            if (target != null) {
                json.put("target", target);
            }
            if (task.getException() != null) {
                json.put("error", String.valueOf(task.getException().getMessage()));
            }
            EngineShim.emitEvent(EventIds.GPGS_OP_RESULT, json.toString());
        } catch (Exception ignored) {
            // Never let a logging failure kill the callback thread.
        }
    }
}
