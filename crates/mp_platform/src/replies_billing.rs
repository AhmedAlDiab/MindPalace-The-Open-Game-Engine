//! Billing + Play Games reply decoders (split from `replies`).

use serde::Deserialize;
// ---------------------------------------------------------------------------
// Play Billing (BILLING_RESULT)
// ---------------------------------------------------------------------------

/// One product from a `product_details` reply.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProductInfo {
    pub product_id: String,
    pub product_type: String,
    pub title: String,
    pub price: String,
}

/// Purchase state mirroring BillingClient (`1`=PURCHASED, `2`=PENDING).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PurchaseState {
    Purchased,
    Pending,
    #[default]
    Unknown,
}

impl PurchaseState {
    pub fn from_code(code: i32) -> Self {
        match code {
            1 => Self::Purchased,
            2 => Self::Pending,
            _ => Self::Unknown,
        }
    }
}

/// One purchase from a purchases reply.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PurchaseInfo {
    pub product_id: String,
    pub purchase_token: String,
    pub state: PurchaseState,
    pub acknowledged: bool,
}

/// Decoded billing result.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum BillingReply {
    Products {
        response_code: i32,
        products: Vec<ProductInfo>,
    },
    Purchases {
        response_code: i32,
        purchases: Vec<PurchaseInfo>,
    },
    Error {
        event: String,
        response_code: i32,
        detail: String,
    },
    #[default]
    Unknown,
}

#[derive(Deserialize, Default)]
struct BillingWire {
    #[serde(default)]
    event: String,
    // A missing result code must never turn a malformed failure into success.
    #[serde(default = "missing_response_code", rename = "responseCode")]
    response_code: i32,
    #[serde(default)]
    products: Vec<ProductWire>,
    #[serde(default)]
    purchases: Vec<PurchaseWire>,
    #[serde(default)]
    detail: String,
}

fn missing_response_code() -> i32 {
    6 // BillingClient.BillingResponseCode.ERROR
}

#[derive(Deserialize, Default)]
struct ProductWire {
    #[serde(default, rename = "productId")]
    product_id: String,
    #[serde(default, rename = "type")]
    product_type: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    price: String,
}

#[derive(Deserialize, Default)]
struct PurchaseWire {
    #[serde(default, rename = "productId")]
    product_id: String,
    #[serde(default, rename = "purchaseToken")]
    purchase_token: String,
    #[serde(default)]
    state: i32,
    #[serde(default)]
    acknowledged: bool,
}

/// Decode a `BILLING_RESULT` payload.
pub fn decode_billing_reply(payload: &[u8]) -> BillingReply {
    decode_billing_reply_with_source(payload).0
}

/// Which callback supplied a purchase list, even when the list is empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PurchaseSource {
    Update,
    Restore(crate::BillingProductType),
}

/// Like `decode_billing_reply`, but distinguishes a live update from each
/// type's restore result without changing the existing `Purchases` variant.
pub fn decode_billing_reply_with_source(payload: &[u8]) -> (BillingReply, Option<PurchaseSource>) {
    let Ok(wire) = serde_json::from_slice::<BillingWire>(payload) else {
        return (BillingReply::Unknown, None);
    };
    let mut source = None;
    let reply = match wire.event.as_str() {
        "product_details" => BillingReply::Products {
            response_code: wire.response_code,
            products: wire
                .products
                .into_iter()
                .map(|p| ProductInfo {
                    product_id: p.product_id,
                    product_type: p.product_type,
                    title: p.title,
                    price: p.price,
                })
                .collect(),
        },
        event @ ("purchases_updated" | "restore_inapp" | "restore_subs") => {
            source = Some(match event {
                "restore_inapp" => PurchaseSource::Restore(crate::BillingProductType::InApp),
                "restore_subs" => PurchaseSource::Restore(crate::BillingProductType::Subs),
                _ => PurchaseSource::Update,
            });
            BillingReply::Purchases {
                response_code: wire.response_code,
                purchases: wire
                    .purchases
                    .into_iter()
                    .map(|p| PurchaseInfo {
                        product_id: p.product_id,
                        purchase_token: p.purchase_token,
                        state: PurchaseState::from_code(p.state),
                        acknowledged: p.acknowledged,
                    })
                    .collect(),
            }
        }
        "" => BillingReply::Unknown,
        event => BillingReply::Error {
            event: event.to_owned(),
            response_code: wire.response_code,
            detail: wire.detail,
        },
    };
    (reply, source)
}

// ---------------------------------------------------------------------------
// Play Games v2 (GPGS_AUTH_RESULT / GPGS_OP_RESULT)
// ---------------------------------------------------------------------------

/// Decoded sign-in result.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum AuthReply {
    SignedIn {
        player_id: Option<String>,
        display_name: Option<String>,
        error: Option<String>,
    },
    SignedOut {
        error: Option<String>,
    },
    #[default]
    Unknown,
}

#[derive(Deserialize, Default)]
struct AuthWire {
    #[serde(default, rename = "signedIn")]
    signed_in: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default, rename = "playerId")]
    player_id: Option<String>,
    #[serde(default, rename = "displayName")]
    display_name: Option<String>,
}

/// Decode a `GPGS_AUTH_RESULT` payload.
pub fn decode_auth_reply(payload: &[u8]) -> AuthReply {
    let Ok(wire) = serde_json::from_slice::<AuthWire>(payload) else {
        return AuthReply::Unknown;
    };
    if wire.signed_in {
        AuthReply::SignedIn {
            player_id: wire.player_id,
            display_name: wire.display_name,
            error: wire.error,
        }
    } else {
        AuthReply::SignedOut { error: wire.error }
    }
}

/// Decoded Play Games operation result (achievements, leaderboards, events,
/// snapshots). `data` carries decoded snapshot bytes on `snapshot_read`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpgsOpReply {
    pub op: String,
    pub ok: bool,
    pub target: Option<String>,
    pub name: Option<String>,
    pub data: Option<Vec<u8>>,
    pub conflict: bool,
    pub error: Option<String>,
}

#[derive(Deserialize, Default)]
struct GpgsOpWire {
    #[serde(default)]
    op: String,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    hex: Option<String>,
    #[serde(default)]
    conflict: bool,
    #[serde(default)]
    error: Option<String>,
}

/// Decode a `GPGS_OP_RESULT` payload.
pub fn decode_gpgs_op_reply(payload: &[u8]) -> GpgsOpReply {
    let Ok(wire) = serde_json::from_slice::<GpgsOpWire>(payload) else {
        return GpgsOpReply::default();
    };
    GpgsOpReply {
        op: wire.op,
        ok: wire.ok,
        target: wire.target,
        name: wire.name,
        data: wire.hex.as_deref().and_then(crate::storage::from_hex),
        conflict: wire.conflict,
        error: wire.error,
    }
}

#[cfg(test)]
#[path = "replies_billing_tests.rs"]
mod tests;
