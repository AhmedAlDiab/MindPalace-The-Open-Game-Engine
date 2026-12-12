package com.mindpalace.m2;

import android.app.Activity;
import android.os.Handler;
import android.os.Looper;

import com.google.android.ump.ConsentInformation;
import com.google.android.ump.ConsentRequestParameters;
import com.google.android.ump.FormError;
import com.google.android.ump.UserMessagingPlatform;

import org.json.JSONObject;

import java.util.function.Consumer;

/**
 * User Messaging Platform consent adapter (user-messaging-platform 4.0.0).
 *
 * <p>Compiled only when an ad feature is on, together with the SDK. Every UMP
 * call runs on the UI thread. Results are one JSON object per request:
 * {@code {"canRequestAds":<bool>,"privacyOptionsRequired":<bool>}} on success,
 * {@code {"error":"<message>","code":<int>}} on failure. The privacy flag is a
 * JSON boolean, never a raw enum name.
 */
public final class ConsentAdapter implements ConsentBridge {
    private final Activity activity;
    private final Handler ui = new Handler(Looper.getMainLooper());

    public ConsentAdapter(Activity activity) {
        this.activity = activity;
    }

    @Override
    public void request(Consumer<String> emit) {
        ConsentRequestParameters params = new ConsentRequestParameters.Builder().build();
        ui.post(() -> UserMessagingPlatform.getConsentInformation(activity).requestConsentInfoUpdate(
                activity,
                params,
                () -> ui.post(() -> UserMessagingPlatform.loadAndShowConsentFormIfRequired(
                        activity,
                        formError -> emit.accept(formError == null
                                ? result(UserMessagingPlatform.getConsentInformation(activity))
                                : error(formError)))),
                formError -> emit.accept(error(formError))));
    }

    @Override
    public void status(Consumer<String> emit) {
        ui.post(() -> emit.accept(result(UserMessagingPlatform.getConsentInformation(activity))));
    }

    @Override
    public void privacyOptions(Consumer<String> emit) {
        ui.post(() -> UserMessagingPlatform.showPrivacyOptionsForm(activity, formError -> {
            if (formError != null) {
                emit.accept(error(formError));
                return;
            }
            emit.accept(result(UserMessagingPlatform.getConsentInformation(activity)));
        }));
    }

    private static String result(ConsentInformation info) {
        boolean canRequestAds = info != null && info.canRequestAds();
        boolean privacyRequired = info != null
                && info.getPrivacyOptionsRequirementStatus()
                == ConsentInformation.PrivacyOptionsRequirementStatus.REQUIRED;
        try {
            return new JSONObject()
                    .put("canRequestAds", canRequestAds)
                    .put("privacyOptionsRequired", privacyRequired)
                    .toString();
        } catch (Exception error) {
            return "{\"error\":\"result failed\",\"code\":0}";
        }
    }

    private String error(FormError formError) {
        ConsentInformation info = UserMessagingPlatform.getConsentInformation(activity);
        if (info.canRequestAds()) {
            return result(info);
        }
        if (formError == null) {
            return "{\"error\":\"unknown\"}";
        }
        String message = formError.getMessage();
        if (message == null) {
            message = "unknown";
        }
        try {
            return new JSONObject()
                    .put("error", message)
                    .put("canRequestAds", false)
                    .put("code", formError.getErrorCode())
                    .toString();
        } catch (Exception ignored) {
            return "{\"error\":\"unknown\"}";
        }
    }
}
