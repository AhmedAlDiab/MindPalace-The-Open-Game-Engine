package com.mindpalace.m2;

import android.app.Activity;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.os.Bundle;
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
 * call runs on the UI thread. Requests report status then fresh status after form close:
 * {@code {"canRequestAds":<bool>,"privacyOptionsRequired":<bool>}} on success,
 * {@code {"error":"<message>","code":<int>}} on failure. The privacy flag is a
 * JSON boolean, never a raw enum name.
 */
public final class ConsentAdapter implements ConsentBridge {
    private final Activity activity;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private volatile boolean destroyed;

    public ConsentAdapter(Activity activity) {
        this.activity = activity;
    }

    @Override
    public void destroy() {
        destroyed = true;
        ui.removeCallbacksAndMessages(null);
    }

    @Override
    public void request(Consumer<String> emit) {
        ui.post(() -> {
            if (destroyed) return;
            if (!hasAdMobApplicationId()) {
                return;
            }
            try {
                ConsentInformation info = UserMessagingPlatform.getConsentInformation(activity);
                info.requestConsentInfoUpdate(activity, new ConsentRequestParameters.Builder().build(), () -> {
                    if (destroyed) return;
                    emitIfAlive(emit, result(info));
                    try {
                        UserMessagingPlatform.loadAndShowConsentFormIfRequired(activity, formError -> {
                            if (formError != null) emitIfAlive(emit, error(formError));
                            emitIfAlive(emit, result(info));
                        });
                    } catch (RuntimeException exception) { emitIfAlive(emit, exception(exception)); emitIfAlive(emit, result(info)); }
                }, formError -> emitIfAlive(emit, error(formError)));
            } catch (RuntimeException exception) { emitIfAlive(emit, exception(exception)); }
        });
    }

    @Override
    public void status(Consumer<String> emit) {
        ui.post(() -> {
            if (destroyed) return;
            if (!hasAdMobApplicationId()) {
                return;
            }
            try { emitIfAlive(emit, result(UserMessagingPlatform.getConsentInformation(activity))); }
            catch (RuntimeException exception) { emitIfAlive(emit, exception(exception)); }
        });
    }

    @Override
    public void privacyOptions(Consumer<String> emit) {
        ui.post(() -> {
            if (destroyed) return;
            if (!hasAdMobApplicationId()) {
                return;
            }
            try {
                ConsentInformation info = UserMessagingPlatform.getConsentInformation(activity);
                emitIfAlive(emit, result(info));
                UserMessagingPlatform.showPrivacyOptionsForm(activity, formError -> {
                    if (formError != null) emitIfAlive(emit, error(formError));
                    emitIfAlive(emit, result(info));
                });
            } catch (RuntimeException exception) { emitIfAlive(emit, exception(exception)); }
        });
    }

    private boolean hasAdMobApplicationId() {
        try {
            PackageManager pm = activity.getPackageManager();
            if (pm == null) return false;
            ApplicationInfo info = pm.getApplicationInfo(
                    activity.getPackageName(), PackageManager.GET_META_DATA);
            Bundle meta = info == null ? null : info.metaData;
            String appId = meta == null ? null : meta.getString("com.google.android.gms.ads.APPLICATION_ID");
            return appId != null && !appId.trim().isEmpty();
        } catch (RuntimeException | PackageManager.NameNotFoundException ignored) {
            return false;
        }
    }

    private void emitIfAlive(Consumer<String> emit, String value) {
        if (!destroyed) emit.accept(value);
    }

    private static String exception(RuntimeException error) {
        try { return new JSONObject().put("error", AdLifecycle.text(error.getMessage(), "consent_failed")).put("code", 0).toString(); }
        catch (Exception ignored) { return "{\"error\":\"consent_failed\",\"code\":0}"; }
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
        if (formError == null) {
            return "{\"error\":\"unknown\"}";
        }
        String message = formError.getMessage();
        if (message == null || message.trim().isEmpty()) {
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
