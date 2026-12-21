package com.mindpalace.m2;

import android.app.Activity;
import android.os.Handler;
import android.os.Looper;

import com.android.billingclient.api.AcknowledgePurchaseParams;
import com.android.billingclient.api.BillingClient;
import com.android.billingclient.api.BillingClientStateListener;
import com.android.billingclient.api.BillingFlowParams;
import com.android.billingclient.api.BillingResult;
import com.android.billingclient.api.ConsumeParams;
import com.android.billingclient.api.PendingPurchasesParams;
import com.android.billingclient.api.ProductDetails;
import com.android.billingclient.api.Purchase;
import com.android.billingclient.api.PurchasesUpdatedListener;
import com.android.billingclient.api.QueryProductDetailsParams;
import com.android.billingclient.api.QueryProductDetailsResult;
import com.android.billingclient.api.QueryPurchasesParams;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Google Play Billing adapter on the Billing 8+ {@link ProductDetails} API
 * (the deprecated {@code SkuDetails} path is never used). Compiled only when
 * the {@code billing-googleplay} feature is on.
 *
 * <p>All results are delivered to Rust as {@code BILLING_RESULT} JSON events.
 */
public final class BillingAdapter implements BillingBridge {
    /** Cap on the reconnect backoff: a long-lived app still retries at most this often. */
    private static final long MAX_BACKOFF_MS = 30_000L;
    private static final int MAX_PENDING = 32;

    private final Activity activity;
    private final EngineShim shim;
    private final BillingClient client;
    private final Map<String, ProductOffer> productCache = new ConcurrentHashMap<>();
    /** Non-purchase commands replayed when the service reconnects. */
    private final ArrayDeque<Runnable> pending = new ArrayDeque<>();
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable reconnect = this::connect;
    private boolean connected;
    private boolean connecting;
    private volatile boolean destroyed;
    private int attempts;

    public BillingAdapter(Activity activity, EngineShim shim) {
        this.activity = activity;
        this.shim = shim;
        PurchasesUpdatedListener listener = (BillingResult result, List<Purchase> purchases) -> {
            if (destroyed) return;
            try {
                JSONObject json = new JSONObject()
                        .put("event", "purchases_updated")
                        .put("responseCode", result.getResponseCode())
                        .put("detail", result.getDebugMessage() == null ? "" : result.getDebugMessage());
                JSONArray array = new JSONArray();
                if (purchases != null) {
                    for (Purchase purchase : purchases) {
                        array.put(new JSONObject()
                                .put("productId", purchase.getProducts().isEmpty() ? "" : purchase.getProducts().get(0))
                                .put("purchaseToken", purchase.getPurchaseToken())
                                .put("state", purchase.getPurchaseState())
                                .put("acknowledged", purchase.isAcknowledged()));
                    }
                }
                json.put("purchases", array);
                shim.emitEvent(EventIds.BILLING_RESULT, json.toString());
            } catch (JSONException | RuntimeException ignored) {
                // Never let a logging failure kill the binder thread.
            }
        };
        client = BillingClient.newBuilder(activity)
                .setListener(listener)
                .enablePendingPurchases(PendingPurchasesParams.newBuilder()
                        .enableOneTimeProducts()
                        .build())
                .build();
        connect();
    }

    /**
     * Open the Play Billing connection.
     *
     * <p>Google Play Billing is a bound service: when the process holding it is
     * updated or killed, the client is disconnected and <em>every</em> call
     * fails until {@code startConnection} is called again. Without the retry
     * below a game keeps running with a dead store: purchases and restores
     * report nothing for the rest of the session.
     */
    private void connect() {
        if (destroyed || connecting) {
            return;
        }
        handler.removeCallbacks(reconnect);
        connecting = true;
        client.startConnection(new BillingClientStateListener() {
            @Override
            public void onBillingSetupFinished(BillingResult result) {
                onMain(() -> {
                    connecting = false;
                    if (result.getResponseCode() != BillingClient.BillingResponseCode.OK) {
                        connected = false;
                        // Report the first failure only: a backoff loop must not
                        // flood the game with one event per attempt.
                        if (attempts == 0) {
                            emitResult("billing_setup", result.getResponseCode(), result.getDebugMessage());
                        }
                        scheduleReconnect();
                        return;
                    }
                    connected = true;
                    attempts = 0;
                    emitResult("billing_setup", result.getResponseCode(), result.getDebugMessage());
                    // A reconnect can follow a Play Store update or a process that
                    // missed `purchases_updated`: re-read what the player owns
                    // before replaying commands that may depend on it.
                    restoreNow();
                    drain();
                });
            }

            @Override
            public void onBillingServiceDisconnected() {
                onMain(() -> {
                    connecting = false;
                    connected = false;
                    emitResult("billing_disconnected", BillingClient.BillingResponseCode.SERVICE_DISCONNECTED,
                            "billing_disconnected_retry");
                    scheduleReconnect();
                });
            }
        });
    }

    /** Retry the connection with exponential backoff (0.5 s doubling, 30 s cap). */
    private void scheduleReconnect() {
        if (destroyed) return;
        handler.removeCallbacks(reconnect);
        attempts++;
        long delay = Math.min(MAX_BACKOFF_MS, 500L << Math.min(attempts - 1, 6));
        handler.postDelayed(reconnect, delay);
    }

    /**
     * Run {@code action} on the main thread: connection callbacks and game
     * commands both touch {@code pending}/{@code connected}, so they must not
     * race.
     */
    private void onMain(Runnable action) {
        Runnable guarded = () -> {
            if (!destroyed) action.run();
        };
        if (Looper.myLooper() == Looper.getMainLooper()) {
            guarded.run();
        } else {
            handler.post(guarded);
        }
    }

    @Override
    public void destroy() {
        if (destroyed) return;
        destroyed = true;
        Runnable cleanup = () -> {
            handler.removeCallbacks(reconnect);
            pending.clear();
            productCache.clear();
            connected = false;
            connecting = false;
            client.endConnection();
        };
        if (Looper.myLooper() == Looper.getMainLooper()) {
            cleanup.run();
        } else {
            handler.post(cleanup);
        }
    }

    /**
     * Run {@code action} now when the service is connected, else queue it in
     * order and start a connection. A full queue reports an error; purchase
     * intents never enter this queue.
     */
    private void whenReady(Runnable action) {
        if (connected) {
            action.run();
            return;
        }
        if (pending.size() >= MAX_PENDING) {
            emitResult("billing_error", BillingClient.BillingResponseCode.ERROR, "billing_queue_full");
            return;
        }
        pending.add(action);
        connect();
    }

    private void drain() {
        Runnable next;
        while (connected && (next = pending.poll()) != null) {
            next.run();
        }
    }

    @Override
    public void queryProducts(String productType, String[] productIds) {
        onMain(() -> whenReady(() -> queryProductsNow(productType, productIds)));
    }

    private static final class ProductOffer {
        final ProductDetails details;
        final String token;
        final String price;

        ProductOffer(ProductDetails details) {
            this.details = details;
            if (BillingClient.ProductType.SUBS.equals(details.getProductType())) {
                List<ProductDetails.SubscriptionOfferDetails> offers = details.getSubscriptionOfferDetails();
                if (offers != null) for (ProductDetails.SubscriptionOfferDetails offer : offers) {
                    if (offer.getOfferToken() == null || offer.getOfferToken().isEmpty()
                            || offer.getPricingPhases() == null
                            || offer.getPricingPhases().getPricingPhaseList().isEmpty()) continue;
                    token = offer.getOfferToken();
                    price = offer.getPricingPhases().getPricingPhaseList().get(0).getFormattedPrice();
                    return;
                }
                price = "";
            } else {
                price = details.getOneTimePurchaseOfferDetails() == null ? ""
                        : details.getOneTimePurchaseOfferDetails().getFormattedPrice();
            }
            token = null;
        }
    }

    private void queryProductsNow(String productType, String[] productIds) {
        String resolvedType = productType(productType);
        List<QueryProductDetailsParams.Product> products = new ArrayList<>();
        if (productIds != null) {
            for (String id : productIds) {
                if (id == null || id.trim().isEmpty()) continue;
                products.add(QueryProductDetailsParams.Product.newBuilder()
                        .setProductId(id)
                        .setProductType(resolvedType)
                        .build());
            }
        }
        if (products.isEmpty()) {
            emitResult("product_details", BillingClient.BillingResponseCode.DEVELOPER_ERROR,
                    "empty_product_ids");
            return;
        }
        QueryProductDetailsParams params = QueryProductDetailsParams.newBuilder()
                .setProductList(products)
                .build();
        client.queryProductDetailsAsync(params, (BillingResult result, QueryProductDetailsResult resultList) -> {
            if (destroyed) return;
            try {
                int code = result.getResponseCode();
                JSONObject json = new JSONObject()
                        .put("event", "product_details")
                        .put("responseCode", code)
                        .put("detail", result.getDebugMessage() == null ? "" : result.getDebugMessage());
                JSONArray array = new JSONArray();
                List<ProductDetails> details = resultList != null ? resultList.getProductDetailsList() : null;
                if (details != null) {
                    for (ProductDetails detail : details) {
                        ProductOffer offer = new ProductOffer(detail);
                        if (code == BillingClient.BillingResponseCode.OK) {
                            productCache.put(detail.getProductType() + ":" + detail.getProductId(), offer);
                        }
                        array.put(new JSONObject()
                                .put("productId", detail.getProductId())
                                .put("type", detail.getProductType())
                                .put("title", detail.getTitle())
                                .put("price", offer.price));
                    }
                }
                json.put("products", array);
                shim.emitEvent(EventIds.BILLING_RESULT, json.toString());
            } catch (JSONException | RuntimeException ignored) {
                // Never let a logging failure kill the binder thread.
            }
        });
    }

    @Override
    public void purchase(String productType, String productId) {
        // The billing flow is an Activity UI action; `onMain` guarantees that.
        onMain(() -> {
            if (productId == null || productId.trim().isEmpty()) {
                emitResult("purchase_error", BillingClient.BillingResponseCode.DEVELOPER_ERROR,
                        "empty_product_id");
                return;
            }
            launchPurchase(productType(productType), productId);
        });
    }

    private void launchPurchase(String productType, String productId) {
        if (!connected || !client.isReady()) {
            emitResult("purchase_error", BillingClient.BillingResponseCode.SERVICE_DISCONNECTED,
                    "billing_disconnected_retry");
            connect();
            return;
        }
        ProductOffer offer = productCache.get(productType + ":" + productId);
        if (offer == null) {
            emitResult("purchase_error", BillingClient.BillingResponseCode.DEVELOPER_ERROR,
                    productId + " not queried");
            return;
        }
        List<BillingFlowParams.ProductDetailsParams> paramsList = new ArrayList<>();
        BillingFlowParams.ProductDetailsParams.Builder params = BillingFlowParams.ProductDetailsParams
                .newBuilder().setProductDetails(offer.details);
        if (BillingClient.ProductType.SUBS.equals(productType)) {
            if (offer.token == null) {
                emitResult("purchase_error", BillingClient.BillingResponseCode.DEVELOPER_ERROR,
                        "subscription_offer_missing");
                return;
            }
            params.setOfferToken(offer.token);
        }
        paramsList.add(params.build());
        BillingFlowParams flowParams = BillingFlowParams.newBuilder()
                .setProductDetailsParamsList(paramsList)
                .build();
        BillingResult launch = client.launchBillingFlow(activity, flowParams);
        if (launch.getResponseCode() != BillingClient.BillingResponseCode.OK) {
            emitResult("purchase_error", launch.getResponseCode(), launch.getDebugMessage());
        }
    }

    @Override
    public void restore() {
        onMain(() -> whenReady(this::restoreNow));
    }

    private void restoreNow() {
        client.queryPurchasesAsync(QueryPurchasesParams.newBuilder()
                        .setProductType(BillingClient.ProductType.INAPP).build(),
                (BillingResult result, List<Purchase> purchases) -> emitPurchases("restore_inapp", result, purchases));
        client.queryPurchasesAsync(QueryPurchasesParams.newBuilder()
                        .setProductType(BillingClient.ProductType.SUBS).build(),
                (BillingResult result, List<Purchase> purchases) -> emitPurchases("restore_subs", result, purchases));
    }

    @Override
    public void acknowledge(String purchaseToken) {
        onMain(() -> {
            if (purchaseToken == null || purchaseToken.trim().isEmpty()) {
                emitResult("acknowledge", BillingClient.BillingResponseCode.DEVELOPER_ERROR,
                        "empty_purchase_token");
                return;
            }
            whenReady(() -> client.acknowledgePurchase(AcknowledgePurchaseParams.newBuilder()
                            .setPurchaseToken(purchaseToken)
                            .build(),
                    result -> emitResult("acknowledge", result.getResponseCode(), result.getDebugMessage())));
        });
    }

    @Override
    public void consume(String purchaseToken) {
        onMain(() -> {
            if (purchaseToken == null || purchaseToken.trim().isEmpty()) {
                emitResult("consume", BillingClient.BillingResponseCode.DEVELOPER_ERROR,
                        "empty_purchase_token");
                return;
            }
            whenReady(() -> client.consumeAsync(ConsumeParams.newBuilder()
                            .setPurchaseToken(purchaseToken)
                            .build(),
                    (result, outToken) -> emitResult("consume", result.getResponseCode(), result.getDebugMessage())));
        });
    }

    private void emitPurchases(String event, BillingResult result, List<Purchase> purchases) {
        if (destroyed) return;
        try {
            JSONObject json = new JSONObject()
                    .put("event", event)
                    .put("responseCode", result.getResponseCode())
                    .put("detail", result.getDebugMessage() == null ? "" : result.getDebugMessage());
            JSONArray array = new JSONArray();
            if (purchases != null) {
                for (Purchase purchase : purchases) {
                    array.put(new JSONObject()
                            .put("productId", purchase.getProducts().isEmpty() ? "" : purchase.getProducts().get(0))
                            .put("purchaseToken", purchase.getPurchaseToken())
                            .put("state", purchase.getPurchaseState())
                            .put("acknowledged", purchase.isAcknowledged()));
                }
            }
            json.put("purchases", array);
            shim.emitEvent(EventIds.BILLING_RESULT, json.toString());
        } catch (JSONException | RuntimeException ignored) {
            // Never let a logging failure kill the binder thread.
        }
    }

    private void emitResult(String event, int responseCode, String detail) {
        if (destroyed) return;
        try {
            shim.emitEvent(EventIds.BILLING_RESULT,
                    new JSONObject().put("event", event).put("responseCode", responseCode)
                            .put("detail", detail == null ? "" : detail).toString());
        } catch (JSONException ignored) {
            // Never let a logging failure kill the binder thread.
        }
    }

    private static String productType(String type) {
        return "subs".equals(type) ? BillingClient.ProductType.SUBS : BillingClient.ProductType.INAPP;
    }
}
