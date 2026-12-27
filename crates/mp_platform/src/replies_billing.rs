//! Billing + Play Games reply decoders (split from `replies`).

use serde::Deserialize;
// ---------------------------------------------------------------------------
// Play Billing (BILLING_RESULT)
// ---------------------------------------------------------------------------

/// One product from a `product_details` reply.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProductInfo {
    /// Product identifier.
    pub product_id: String,
    /// Product type.
    pub product_type: String,
    /// Title.
    pub title: String,
    /// Price.
    pub price: String,
}

/// Purchase state mirroring BillingClient (`1`=PURCHASED, `2`=PENDING).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PurchaseState {
    /// Purchased variant.
    Purchased,
    /// Pending variant.
    Pending,
    #[default]
    /// Unknown variant.
    Unknown,
}

impl PurchaseState {
    /// Construct from code.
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
    /// Product identifier.
    pub product_id: String,
    /// Purchase token.
    pub purchase_token: String,
    /// State.
    pub state: PurchaseState,
    /// Whether acknowledged is enabled.
    pub acknowledged: bool,
}

/// Decoded billing result.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum BillingReply {
    /// Products variant.
    Products {
        /// Response code.
        response_code: i32,
        /// Products.
        products: Vec<ProductInfo>,
    },
    /// Purchases variant.
    Purchases {
        /// Response code.
        response_code: i32,
        /// Purchases.
        purchases: Vec<PurchaseInfo>,
    },
    /// Error variant.
    Error {
        /// Event.
        event: String,
        /// Response code.
        response_code: i32,
        /// Detail.
        detail: String,
    },
    #[default]
    /// Unknown variant.
    Unknown,
}

impl BillingReply {
    /// True when the reply represents a `BillingResponseCode.OK` (`0`) result.
    pub fn is_ok(&self) -> bool {
        match self {
            Self::Products { response_code, .. }
            | Self::Purchases { response_code, .. }
            | Self::Error { response_code, .. } => *response_code == 0,
            Self::Unknown => false,
        }
    }
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn null_as_missing_code<'de, D>(deserializer: D) -> Result<i32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<i32>::deserialize(deserializer)?.unwrap_or_else(missing_response_code))
}

#[derive(Deserialize, Default)]
struct BillingWire {
    #[serde(default, deserialize_with = "null_as_default")]
    event: String,
    // A missing result code must never turn a malformed failure into success.
    #[serde(
        default = "missing_response_code",
        deserialize_with = "null_as_missing_code",
        rename = "responseCode"
    )]
    response_code: i32,
    #[serde(default, deserialize_with = "null_as_default")]
    products: Vec<ProductWire>,
    #[serde(default, deserialize_with = "null_as_default")]
    purchases: Vec<PurchaseWire>,
    #[serde(default, deserialize_with = "null_as_default")]
    detail: String,
}

fn missing_response_code() -> i32 {
    6 // BillingClient.BillingResponseCode.ERROR
}

#[derive(Deserialize, Default)]
struct ProductWire {
    #[serde(default, deserialize_with = "null_as_default", rename = "productId")]
    product_id: String,
    #[serde(default, deserialize_with = "null_as_default", rename = "type")]
    product_type: String,
    #[serde(default, deserialize_with = "null_as_default")]
    title: String,
    #[serde(default, deserialize_with = "null_as_default")]
    price: String,
}

#[derive(Deserialize, Default)]
struct PurchaseWire {
    #[serde(default, deserialize_with = "null_as_default", rename = "productId")]
    product_id: String,
    #[serde(
        default,
        deserialize_with = "null_as_default",
        rename = "purchaseToken"
    )]
    purchase_token: String,
    #[serde(default, deserialize_with = "null_as_default")]
    state: i32,
    #[serde(default, deserialize_with = "null_as_default")]
    acknowledged: bool,
}

/// Decode a `BILLING_RESULT` payload.
pub fn decode_billing_reply(payload: &[u8]) -> BillingReply {
    decode_billing_reply_with_source(payload).0
}

/// Which callback supplied a purchase list, even when the list is empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PurchaseSource {
    /// Update variant.
    Update,
    /// Restore variant.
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
    /// Signed in variant.
    SignedIn {
        /// Player identifier.
        player_id: Option<String>,
        /// Display name.
        display_name: Option<String>,
        /// Error.
        error: Option<String>,
    },
    /// Signed out variant.
    SignedOut {
        /// Error.
        error: Option<String>,
    },
    #[default]
    /// Unknown variant.
    Unknown,
}

#[derive(Deserialize, Default)]
struct AuthWire {
    #[serde(default, rename = "signedIn")]
    signed_in: Option<bool>,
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
    match wire.signed_in {
        Some(true) => AuthReply::SignedIn {
            player_id: wire.player_id,
            display_name: wire.display_name,
            error: wire.error,
        },
        Some(false) => AuthReply::SignedOut { error: wire.error },
        None => AuthReply::Unknown,
    }
}

/// Decoded Play Games operation result (achievements, leaderboards, events,
/// snapshots). `data` carries decoded snapshot bytes on `snapshot_read`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpgsOpReply {
    /// Op.
    pub op: String,
    /// Whether success flag is enabled.
    pub ok: bool,
    /// Target.
    pub target: Option<String>,
    /// Name.
    pub name: Option<String>,
    /// Data.
    pub data: Option<Vec<u8>>,
    /// Whether conflict is enabled.
    pub conflict: bool,
    /// Error.
    pub error: Option<String>,
}

#[derive(Deserialize, Default)]
struct GpgsOpWire {
    #[serde(default, deserialize_with = "null_as_default")]
    op: String,
    #[serde(default, deserialize_with = "null_as_default")]
    ok: bool,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    hex: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    conflict: bool,
    #[serde(default)]
    error: Option<String>,
}

/// Decode a `GPGS_OP_RESULT` payload.
pub fn decode_gpgs_op_reply(payload: &[u8]) -> GpgsOpReply {
    let Ok(wire) = serde_json::from_slice::<GpgsOpWire>(payload) else {
        return GpgsOpReply::default();
    };
    let mut ok = wire.ok;
    let mut error = wire.error;
    let data = match wire.hex.as_deref() {
        Some(hex) => match crate::storage::from_hex(hex) {
            Some(bytes) => Some(bytes),
            None => {
                ok = false;
                if error.is_none() {
                    error = Some("bad_hex".to_owned());
                }
                None
            }
        },
        None => None,
    };
    GpgsOpReply {
        op: wire.op,
        ok,
        target: wire.target,
        name: wire.name,
        data,
        conflict: wire.conflict,
        error,
    }
}

#[cfg(test)]
#[path = "replies_billing_tests.rs"]
mod tests;
