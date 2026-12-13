package com.mindpalace.m2;

/**
 * Google Play Billing adapter contract (Billing 8+ {@code ProductDetails}
 * API). Only compiled when the {@code billing-googleplay} feature is on.
 *
 * <p>{@code productType} is {@code "inapp"} or {@code "subs"}.
 */
public interface BillingBridge {
    void queryProducts(String productType, String[] productIds);

    void purchase(String productType, String productId);

    void restore();

    void acknowledge(String purchaseToken);

    void consume(String purchaseToken);

    void destroy();
}
