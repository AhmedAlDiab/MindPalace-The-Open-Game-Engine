package com.mindpalace.m2;

/**
 * Play Games Services v2 adapter contract. Only compiled when the
 * {@code play-games} feature is on.
 */
public interface GamesBridge {
    void signIn();

    void unlockAchievement(String id);

    void incrementAchievement(String id, int steps);

    void showAchievements();

    void submitScore(String leaderboardId, long score);

    /** {@code leaderboardId} may be null to show the all-leaderboards UI. */
    void showLeaderboard(String leaderboardId);

    void submitEvent(String eventId, long amount);
}
