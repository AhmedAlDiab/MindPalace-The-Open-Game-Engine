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

    /** Open (and with {@code create}, create) a saved-game snapshot. */
    void snapshotOpen(String name, boolean create);

    /** Read a snapshot's bytes as hex. */
    void snapshotRead(String name);

    /**
     * Write and commit a snapshot. Null/absent policy defaults to most recently modified.
     * Android manual policy immediately returns {@code ok:false,
     * error:manual_conflict_resolution_unsupported} before opening the slot.
     * Unknown non-null policies return {@code ok:false, error:unknown_conflict_policy}.
     *
     * @param policy {@code most_recently_modified}, {@code longest_playtime} or
     *     {@code manual}
     */
    void snapshotCommit(String name, byte[] value, String policy);

    void destroy();
}
