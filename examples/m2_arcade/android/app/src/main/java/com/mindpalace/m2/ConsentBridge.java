package com.mindpalace.m2;

import java.util.function.Consumer;

/**
 * UMP consent contract. Implemented only by the {@code ads-common} feature
 * source set, so the base build compiles {@link EngineShim} without the SDK.
 *
 * <p>Every method calls {@code emit} on the UI thread with a JSON
 * object: {@code {"canRequestAds":true,"privacyOptionsRequired":false}} or
 * {@code {"error":"...","code":3}}. Forms report initial status and fresh
 * status after dismissal, with a separate error result if needed.
 */
public interface ConsentBridge {
    void request(Consumer<String> emit);

    void status(Consumer<String> emit);

    void privacyOptions(Consumer<String> emit);

    void destroy();
}
