/// Play Games Services v2 and Tasks stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "com/google/android/gms/tasks/OnCompleteListener.java",
            r#"package com.google.android.gms.tasks;
public interface OnCompleteListener<T> { void onComplete(Task<T> task); }
"#,
        ),
        (
            "com/google/android/gms/tasks/Task.java",
            r#"package com.google.android.gms.tasks;
public class Task<T> {
    public boolean successful = true, canceled = false;
    public T result;
    public Exception exception;
    public boolean isSuccessful() { return successful && !canceled; }
    public boolean isCanceled() { return canceled; }
    public T getResult() { return result; }
    public Exception getException() { return exception; }
    public Task<T> addOnCompleteListener(OnCompleteListener<T> l) { if (l != null) l.onComplete(this); return this; }
}
"#,
        ),
        (
            "com/google/android/gms/games/AuthenticationResult.java",
            r#"package com.google.android.gms.games;
public class AuthenticationResult { public boolean authenticated = true; public boolean isAuthenticated() { return authenticated; } }
"#,
        ),
        (
            "com/google/android/gms/games/Player.java",
            r#"package com.google.android.gms.games;
public class Player { public String getPlayerId() { return "p1"; } public String getDisplayName() { return "PlayerOne"; } }
"#,
        ),
        (
            "com/google/android/gms/games/GamesSignInClient.java",
            r#"package com.google.android.gms.games;
import com.google.android.gms.tasks.Task;
public class GamesSignInClient {
    public static Task<AuthenticationResult> nextSignIn;
    public Task<AuthenticationResult> signIn() {
        if (nextSignIn != null) return nextSignIn;
        Task<AuthenticationResult> t = new Task<>(); t.result = new AuthenticationResult(); return t;
    }
}
"#,
        ),
        (
            "com/google/android/gms/games/PlayersClient.java",
            r#"package com.google.android.gms.games;
import com.google.android.gms.tasks.Task;
public class PlayersClient {
    public Task<Player> getCurrentPlayer() { Task<Player> t = new Task<>(); t.result = new Player(); return t; }
}
"#,
        ),
        (
            "com/google/android/gms/games/AchievementsClient.java",
            r#"package com.google.android.gms.games;
import android.content.Intent;
import com.google.android.gms.tasks.Task;
public class AchievementsClient {
    public Task<Void> unlockImmediate(String id) { return new Task<>(); }
    public Task<Boolean> incrementImmediate(String id, int steps) { return new Task<>(); }
    public Task<Intent> getAchievementsIntent() { Task<Intent> t = new Task<>(); t.result = new Intent(); return t; }
}
"#,
        ),
        (
            "com/google/android/gms/games/LeaderboardsClient.java",
            r#"package com.google.android.gms.games;
import android.content.Intent;
import com.google.android.gms.tasks.Task;
public class LeaderboardsClient {
    public Task<Void> submitScoreImmediate(String id, long score) { return new Task<>(); }
    public Task<Intent> getAllLeaderboardsIntent() { Task<Intent> t = new Task<>(); t.result = new Intent(); return t; }
    public Task<Intent> getLeaderboardIntent(String id) { Task<Intent> t = new Task<>(); t.result = new Intent(); return t; }
}
"#,
        ),
        (
            "com/google/android/gms/games/EventsClient.java",
            r#"package com.google.android.gms.games;
public class EventsClient { public void increment(String id, int amount) {} }
"#,
        ),
        (
            "com/google/android/gms/games/snapshot/SnapshotContents.java",
            r#"package com.google.android.gms.games.snapshot;
public class SnapshotContents {
    public byte[] bytes = new byte[]{1, 2};
    public boolean writeOk = true;
    public byte[] readFully() { return bytes; }
    public boolean writeBytes(byte[] b) { return writeOk; }
}
"#,
        ),
        (
            "com/google/android/gms/games/snapshot/Snapshot.java",
            r#"package com.google.android.gms.games.snapshot;
public class Snapshot {
    public boolean closed;
    public final SnapshotContents contents = new SnapshotContents();
    public SnapshotContents getSnapshotContents() { return contents; }
}
"#,
        ),
        (
            "com/google/android/gms/games/snapshot/SnapshotMetadataChange.java",
            r#"package com.google.android.gms.games.snapshot;
public class SnapshotMetadataChange {
    public static final class Builder {
        public Builder setDescription(String d) { return this; }
        public SnapshotMetadataChange build() { return new SnapshotMetadataChange(); }
    }
}
"#,
        ),
        (
            "com/google/android/gms/games/SnapshotsClient.java",
            r#"package com.google.android.gms.games;
import com.google.android.gms.games.snapshot.*;
import com.google.android.gms.tasks.Task;
public class SnapshotsClient {
    public static final int RESOLUTION_POLICY_LONGEST_PLAYTIME = 1, RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED = 3, RESOLUTION_POLICY_MANUAL = -1;
    public static int lastPolicy = -999;
    public static Task<DataOrConflict<Snapshot>> nextOpen;
    public static Task<?> nextCommit;
    public static final class Conflict<T> {
        public Snapshot snapshot = new Snapshot(), conflicting = new Snapshot();
        public Snapshot getSnapshot() { return snapshot; }
        public Snapshot getConflictingSnapshot() { return conflicting; }
    }
    public static final class DataOrConflict<T> {
        public boolean conflict;
        public T data = null;
        public Conflict<T> conflictObj;
        public boolean isConflict() { return conflict; }
        public T getData() { return data; }
        public Conflict<T> getConflict() { return conflictObj; }
    }
    public Task<DataOrConflict<Snapshot>> open(String name, boolean create, int policy) {
        lastPolicy = policy;
        if (nextOpen != null) return nextOpen;
        Task<DataOrConflict<Snapshot>> t = new Task<>();
        DataOrConflict<Snapshot> d = new DataOrConflict<>();
        d.data = new Snapshot();
        t.result = d;
        return t;
    }
    public Task<?> commitAndClose(Snapshot s, SnapshotMetadataChange m) { s.closed = true; return nextCommit != null ? nextCommit : new Task<>(); }
    public void discardAndClose(Snapshot s) { s.closed = true; }
}
"#,
        ),
        (
            "com/google/android/gms/games/PlayGames.java",
            r#"package com.google.android.gms.games;
import android.app.Activity;
public final class PlayGames {
    public static GamesSignInClient getGamesSignInClient(Activity a) { return new GamesSignInClient(); }
    public static PlayersClient getPlayersClient(Activity a) { return new PlayersClient(); }
    public static AchievementsClient getAchievementsClient(Activity a) { return new AchievementsClient(); }
    public static LeaderboardsClient getLeaderboardsClient(Activity a) { return new LeaderboardsClient(); }
    public static EventsClient getEventsClient(Activity a) { return new EventsClient(); }
    public static SnapshotsClient getSnapshotsClient(Activity a) { return new SnapshotsClient(); }
}
"#,
        ),
    ]
}
