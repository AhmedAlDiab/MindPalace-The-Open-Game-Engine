package com.mindpalace.m2;

import android.app.Activity;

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

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Google Play Billing adapter on the Billing 8+ {@link ProductDetails} API
 * (the deprecated {@code SkuDetails} path is never used). Compiled only when
 * the {@code billing-googleplay} feature is on.
 *
 * <p>All results are delivered to Rust as {@code BILLING_RESULT} JSON events.
 */
public final class BillingAdapter implements BillingBridge {
    private final Activity activity;
    private final BillingClient client;
    private final Map<String, ProductDetails> productCache = new HashMap<>();

    public BillingAdapter(Activity activity) {
        this.activity = activity;
        PurchasesUpdatedListener listener = (BillingResult result, List<Purchase> purchases) -> {
            try {
                JSONObject json = new JSONObject()
                        .put("event", "purchases_updated")
                        .put("responseCode", result.getResponseCode());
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
                EngineShim.emitEvent(EventIds.BILLING_RESULT, json.toString());
            } catch (JSONException ignored) {
                // Never let a logging failure kill the binder thread.
            }
        };
        client = BillingClient.newBuilder(activity)
                .setListener(listener)
                .enablePendingPurchases(PendingPurchasesParams.newBuilder()
                        .enableOneTimeProducts()
                        .build())
                .build();
        client.startConnection(new BillingClientStateListener() {
            @Override
            public void onBillingSetupFinished(BillingResult result) {
                emitSimple("billing_setup", result.getResponseCode());
            }

            @Override
            public void onBillingServiceDisconnected() {
                emitSimple("billing_disconnected", -1);
            }
        });
    }

    @Override
    public void queryProducts(String productType, String[] productIds) {
        List<QueryProductDetailsParams.Product> products = new ArrayList<>();
        for (String id : productIds) {
            products.add(QueryProductDetailsParams.Product.newBuilder()
                    .setProductId(id)
                    .setProductType(productType(productType))
                    .build());
        }
        QueryProductDetailsParams params = QueryProductDetailsParams.newBuilder()
                .setProductList(products)
                .build();
        client.queryProductDetailsAsync(params, (BillingResult result, QueryProductDetailsResult resultList) -> {
            try {
                JSONObject json = new JSONObject()
                        .put("event", "product_details")
                        .put("responseCode", result.getResponseCode());
                JSONArray array = new JSONArray();
                List<ProductDetails> details = resultList != null ? resultList.getProductDetailsList() : null;
                if (details != null) {
                    for (ProductDetails detail : details) {
                        productCache.put(detail.getProductId(), detail);
                        array.put(new JSONObject()
                                .put("productId", detail.getProductId())
                                .put("type", detail.getProductType())
                                .put("title", detail.getTitle())
                                .put("price", detail.getOneTimePurchaseOfferDetails() != null
                                        ? detail.getOneTimePurchaseOfferDetails().getFormattedPrice()
                                        : detail.getSubscriptionOfferDetails() != null
                                                && !detail.getSubscriptionOfferDetails().isEmpty()
                                                && detail.getSubscriptionOfferDetails().get(0).getPricingPhases() != null
                                                ? detail.getSubscriptionOfferDetails().get(0).getPricingPhases()
                                                        .getPricingPhaseList().get(0).getFormattedPrice()
                                                : ""));
                    }
                }
                json.put("products", array);
                EngineShim.emitEvent(EventIds.BILLING_RESULT, json.toString());
            } catch (JSONException ignored) {
                // Never let a logging failure kill the binder thread.
            }
        });
    }

    @Override
    public void purchase(String productType, String productId) {
        ProductDetails details = productCache.get(productId);
        if (details == null) {
            emitSimple("purchase_error", productId + " not queried");
            return;
        }
        List<BillingFlowParams.ProductDetailsParams> paramsList = new ArrayList<>();
        paramsList.add(BillingFlowParams.ProductDetailsParams.newBuilder()
                .setProductDetails(details)
                .build());
        BillingFlowParams flowParams = BillingFlowParams.newBuilder()
                .setProductDetailsParamsList(paramsList)
                .build();
        client.launchBillingFlow(activity, flowParams);
    }

    @Override
    public void restore() {
        client.queryPurchasesAsync(QueryPurchasesParams.newBuilder()
                        .setProductType(BillingClient.ProductType.INAPP).build(),
                (BillingResult result, List<Purchase> purchases) -> emitPurchases("restore_inapp", result, purchases));
        client.queryPurchasesAsync(QueryPurchasesParams.newBuilder()
                        .setProductType(BillingClient.ProductType.SUBS).build(),
                (BillingResult result, List<Purchase> purchases) -> emitPurchases("restore_subs", result, purchases));
    }

    @Override
    public void acknowledge(String purchaseToken) {
        client.acknowledgePurchase(AcknowledgePurchaseParams.newBuilder()
                        .setPurchaseToken(purchaseToken)
                        .build(),
                result -> emitSimple("acknowledge", result.getResponseCode() + " token=" + purchaseToken));
    }

    @Override
    public void consume(String purchaseToken) {
        client.consumeAsync(ConsumeParams.newBuilder()
                        .setPurchaseToken(purchaseToken)
                        .build(),
                (result, outToken) -> emitSimple("consume", result.getResponseCode() + " token=" + outToken));
    }

    private void emitPurchases(String event, BillingResult result, List<Purchase> purchases) {
        try {
            JSONObject json = new JSONObject()
                    .put("event", event)
                    .put("responseCode", result.getResponseCode());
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
            EngineShim.emitEvent(EventIds.BILLING_RESULT, json.toString());
        } catch (JSONException ignored) {
            // Never let a logging failure kill the binder thread.
        }
    }

    private static void emitSimple(String event, String detail) {
        try {
            EngineShim.emitEvent(EventIds.BILLING_RESULT,
                    new JSONObject().put("event", event).put("detail", detail).toString());
        } catch (JSONException ignored) {
            // Never let a logging failure kill the binder thread.
        }
    }

    private static void emitSimple(String event, int code) {
        emitSimple(event, "responseCode=" + code);
    }

    private static String productType(String type) {
        return "subs".equals(type) ? BillingClient.ProductType.SUBS : BillingClient.ProductType.INAPP;
    }
}
