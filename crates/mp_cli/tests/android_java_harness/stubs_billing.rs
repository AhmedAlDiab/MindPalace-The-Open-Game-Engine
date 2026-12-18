/// Google Play Billing v8 stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "com/android/billingclient/api/BillingResult.java",
            r#"package com.android.billingclient.api;
public class BillingResult {
    public int code = 0;
    public String debug = "";
    public int getResponseCode() { return code; }
    public String getDebugMessage() { return debug; }
}
"#,
        ),
        (
            "com/android/billingclient/api/Purchase.java",
            r#"package com.android.billingclient.api;
import java.util.List;
public class Purchase {
    public List<String> products = List.of("coins");
    public String token = "tok_secret_123";
    public int state = 1;
    public boolean ack = false;
    public List<String> getProducts() { return products; }
    public String getPurchaseToken() { return token; }
    public int getPurchaseState() { return state; }
    public boolean isAcknowledged() { return ack; }
}
"#,
        ),
        (
            "com/android/billingclient/api/ProductDetails.java",
            r#"package com.android.billingclient.api;
import java.util.List;
public class ProductDetails {
    public String id = "coins", type = "inapp", title = "Coins", price = "$0.99", offerToken = "offer_tok";
    public String getProductId() { return id; }
    public String getProductType() { return type; }
    public String getTitle() { return title; }
    public OneTimePurchaseOfferDetails getOneTimePurchaseOfferDetails() { return new OneTimePurchaseOfferDetails(); }
    public List<SubscriptionOfferDetails> getSubscriptionOfferDetails() { return List.of(); }
    public final class OneTimePurchaseOfferDetails { public String getFormattedPrice() { return price; } }
    public final class SubscriptionOfferDetails {
        public String getOfferToken() { return offerToken; }
        public PricingPhases getPricingPhases() { return new PricingPhases(); }
    }
    public final class PricingPhases { public List<PricingPhase> getPricingPhaseList() { return List.of(new PricingPhase()); } }
    public final class PricingPhase { public String getFormattedPrice() { return price; } }
}
"#,
        ),
        (
            "com/android/billingclient/api/QueryProductDetailsResult.java",
            r#"package com.android.billingclient.api;
import java.util.List;
public class QueryProductDetailsResult {
    public List<ProductDetails> list = List.of();
    public List<ProductDetails> getProductDetailsList() { return list; }
}
"#,
        ),
        (
            "com/android/billingclient/api/BillingClientStateListener.java",
            r#"package com.android.billingclient.api;
public interface BillingClientStateListener { void onBillingSetupFinished(BillingResult result); void onBillingServiceDisconnected(); }
"#,
        ),
        (
            "com/android/billingclient/api/PurchasesUpdatedListener.java",
            r#"package com.android.billingclient.api;
import java.util.List;
public interface PurchasesUpdatedListener { void onPurchasesUpdated(BillingResult r, List<Purchase> p); }
"#,
        ),
        (
            "com/android/billingclient/api/PendingPurchasesParams.java",
            r#"package com.android.billingclient.api;
public class PendingPurchasesParams {
    public static final class Builder { public Builder enableOneTimeProducts() { return this; } public PendingPurchasesParams build() { return new PendingPurchasesParams(); } }
    public static Builder newBuilder() { return new Builder(); }
}
"#,
        ),
        (
            "com/android/billingclient/api/QueryProductDetailsParams.java",
            r#"package com.android.billingclient.api;
import java.util.List;
public class QueryProductDetailsParams {
    public static final class Product {
        public static final class Builder {
            public Builder setProductId(String id) { return this; }
            public Builder setProductType(String t) { return this; }
            public Product build() { return new Product(); }
        }
        public static Builder newBuilder() { return new Builder(); }
    }
    public static final class Builder { public Builder setProductList(List<Product> p) { return this; } public QueryProductDetailsParams build() { return new QueryProductDetailsParams(); } }
    public static Builder newBuilder() { return new Builder(); }
}
"#,
        ),
        (
            "com/android/billingclient/api/BillingFlowParams.java",
            r#"package com.android.billingclient.api;
import java.util.List;
public class BillingFlowParams {
    public static final class ProductDetailsParams {
        public static final class Builder {
            public Builder setProductDetails(ProductDetails d) { return this; }
            public Builder setOfferToken(String t) { return this; }
            public ProductDetailsParams build() { return new ProductDetailsParams(); }
        }
        public static Builder newBuilder() { return new Builder(); }
    }
    public static final class Builder { public Builder setProductDetailsParamsList(List<ProductDetailsParams> l) { return this; } public BillingFlowParams build() { return new BillingFlowParams(); } }
    public static Builder newBuilder() { return new Builder(); }
}
"#,
        ),
        (
            "com/android/billingclient/api/QueryPurchasesParams.java",
            r#"package com.android.billingclient.api;
public class QueryPurchasesParams {
    public static final class Builder { public Builder setProductType(String t) { return this; } public QueryPurchasesParams build() { return new QueryPurchasesParams(); } }
    public static Builder newBuilder() { return new Builder(); }
}
"#,
        ),
        (
            "com/android/billingclient/api/AcknowledgePurchaseParams.java",
            r#"package com.android.billingclient.api;
public class AcknowledgePurchaseParams {
    public static final class Builder { public Builder setPurchaseToken(String t) { return this; } public AcknowledgePurchaseParams build() { return new AcknowledgePurchaseParams(); } }
    public static Builder newBuilder() { return new Builder(); }
}
"#,
        ),
        (
            "com/android/billingclient/api/ConsumeParams.java",
            r#"package com.android.billingclient.api;
public class ConsumeParams {
    public static final class Builder { public Builder setPurchaseToken(String t) { return this; } public ConsumeParams build() { return new ConsumeParams(); } }
    public static Builder newBuilder() { return new Builder(); }
}
"#,
        ),
        (
            "com/android/billingclient/api/BillingClient.java",
            r#"package com.android.billingclient.api;
import android.app.Activity;
import java.util.List;
public class BillingClient {
    public static final class BillingResponseCode {
        public static final int OK = 0, SERVICE_DISCONNECTED = -1, USER_CANCELED = 1, DEVELOPER_ERROR = 5, ERROR = 6;
    }
    public static final class ProductType { public static final String INAPP = "inapp", SUBS = "subs"; }
    public interface ProductDetailsResponseListener { void onProductDetailsResponse(BillingResult r, QueryProductDetailsResult l); }
    public interface PurchasesResponseListener { void onQueryPurchasesResponse(BillingResult r, List<Purchase> p); }
    public interface AcknowledgePurchaseResponseListener { void onAcknowledgePurchaseResponse(BillingResult r); }
    public interface ConsumeResponseListener { void onConsumeResponse(BillingResult r, String t); }
    public static final class Builder {
        public Builder setListener(PurchasesUpdatedListener l) { lastPurchasesListener = l; return this; }
        public Builder enablePendingPurchases(PendingPurchasesParams p) { return this; }
        public BillingClient build() { return new BillingClient(); }
    }
    public static PurchasesUpdatedListener lastPurchasesListener;
    public static BillingClientStateListener lastStateListener;
    public static int nextQueryCode = 0;
    public static List<ProductDetails> nextProducts = List.of(new ProductDetails());
    public static boolean endCalled = false;
    public static Builder newBuilder(Activity a) { return new Builder(); }
    public boolean isReady() { return true; }
    public void startConnection(BillingClientStateListener l) {
        lastStateListener = l;
        BillingResult r = new BillingResult(); r.code = 0; r.debug = "ok";
        l.onBillingSetupFinished(r);
    }
    public void endConnection() { endCalled = true; }
    public void queryProductDetailsAsync(QueryProductDetailsParams p, ProductDetailsResponseListener l) {
        BillingResult r = new BillingResult(); r.code = nextQueryCode; r.debug = nextQueryCode == 0 ? "ok" : "query_failed";
        QueryProductDetailsResult res = new QueryProductDetailsResult(); res.list = nextProducts;
        l.onProductDetailsResponse(r, res);
    }
    public BillingResult launchBillingFlow(Activity a, BillingFlowParams p) { return new BillingResult(); }
    public void queryPurchasesAsync(QueryPurchasesParams p, PurchasesResponseListener l) {
        BillingResult r = new BillingResult(); r.code = 0; r.debug = "restored";
        l.onQueryPurchasesResponse(r, List.of(new Purchase()));
    }
    public void acknowledgePurchase(AcknowledgePurchaseParams p, AcknowledgePurchaseResponseListener l) {
        BillingResult r = new BillingResult(); r.code = 0; r.debug = "acked";
        l.onAcknowledgePurchaseResponse(r);
    }
    public void consumeAsync(ConsumeParams p, ConsumeResponseListener l) {
        BillingResult r = new BillingResult(); r.code = 0; r.debug = "consumed";
        l.onConsumeResponse(r, "tok");
    }
}
"#,
        ),
    ]
}
