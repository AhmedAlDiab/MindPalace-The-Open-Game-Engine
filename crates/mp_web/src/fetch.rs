//! Bounded relative asset fetching for the browser host.

use std::path::Path;
use std::sync::Arc;

use mp_platform::AssetSource;
use mp_platform::assets::MemoryAssetSource;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::bundle::{BundleManifest, WebOptions, validate_bundle_path};
use crate::error::WebError;

const MAX_MANIFEST_BYTES: usize = 1024 * 1024;

/// Validated bundle data ready for app construction by the browser host.
#[allow(dead_code)]
pub(crate) struct LoadedBundle {
    pub(crate) manifest: BundleManifest,
    pub(crate) source: Arc<dyn AssetSource>,
    pub(crate) scene: mp_schema::Scene,
}

/// Fetch and validate the manifest, then sequentially fetch every asset.
#[allow(dead_code)]
pub(crate) async fn load_bundle(options: &WebOptions) -> Result<LoadedBundle, WebError> {
    let window = web_sys::window().ok_or_else(|| WebError::new("browser window is unavailable"))?;
    let manifest_url = encode_relative_path(&options.manifest_path).map_err(WebError::new)?;
    let manifest_bytes = fetch_bytes(&window, &manifest_url, MAX_MANIFEST_BYTES).await?;
    let manifest: BundleManifest = serde_json::from_slice(&manifest_bytes)?;
    manifest.validate(options).map_err(WebError::new)?;
    let mut memory = MemoryAssetSource::new(options.max_total_asset_bytes, options.max_assets);
    let mut used_bytes = 0usize;
    for path in &manifest.assets {
        let claimed = used_bytes
            .checked_add(path.len())
            .ok_or_else(|| WebError::new("asset byte budget overflow"))?;
        let remaining = options
            .max_total_asset_bytes
            .checked_sub(claimed)
            .ok_or_else(|| WebError::new("asset byte budget exceeded"))?;
        let url = encode_relative_path(path).map_err(WebError::new)?;
        let bytes = fetch_bytes(&window, &url, remaining).await?;
        let logical_path = crate::bundle::logical_asset_key(path);
        let payload_len = bytes.len();
        memory.insert(logical_path, bytes).map_err(|error| {
            WebError::new(format!("could not store asset {logical_path}: {error}"))
        })?;
        used_bytes = claimed
            .checked_add(payload_len)
            .ok_or_else(|| WebError::new("asset byte budget overflow"))?;
    }
    if !manifest.assets.iter().any(|asset| asset == &manifest.scene) {
        return Err(WebError::new(format!(
            "manifest scene {:?} is not listed in assets",
            manifest.scene
        )));
    }
    let source: Arc<dyn AssetSource> = Arc::new(memory);
    let scene_text = source
        .read_string(Path::new(&manifest.scene))
        .map_err(|error| {
            WebError::new(format!("could not read scene {}: {error}", manifest.scene))
        })?;
    let scene = mp_schema::validate_scene(&manifest.scene, &scene_text).map_err(|report| {
        WebError::new(format!(
            "scene {} failed validation: {:?}",
            manifest.scene, report.errors
        ))
    })?;
    Ok(LoadedBundle {
        manifest,
        source,
        scene,
    })
}

fn encode_relative_path(path: &str) -> Result<String, String> {
    validate_bundle_path(path)?;
    let mut encoded = String::with_capacity(path.len());
    for (index, segment) in path.split('/').enumerate() {
        if index > 0 {
            encoded.push('/');
        }
        let value = js_sys::encode_uri_component(segment)
            .as_string()
            .ok_or_else(|| format!("could not URL-encode path segment {segment:?}"))?;
        encoded.push_str(&value);
    }
    Ok(encoded)
}

async fn fetch_bytes(
    window: &web_sys::Window,
    url: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, WebError> {
    let init = web_sys::RequestInit::new();
    init.set_method("GET");
    init.set_mode(web_sys::RequestMode::SameOrigin);
    let request = web_sys::Request::new_with_str_and_init(url, &init).map_err(|error| {
        WebError::new(format!("invalid request for {url}: {}", js_error(&error)))
    })?;
    let response_value = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|error| WebError::new(format!("fetch {url} failed: {}", js_error(&error))))?;
    let response: web_sys::Response = response_value
        .dyn_into()
        .map_err(|_| WebError::new(format!("fetch {url} did not return a Response")))?;
    if !response.ok() {
        return Err(WebError::new(format!(
            "fetch {url} failed with HTTP {}",
            response.status()
        )));
    }
    if let Ok(Some(length)) = response.headers().get("content-length")
        && let Ok(length) = length.trim().parse::<usize>()
        && length > max_bytes
    {
        return Err(WebError::new(format!(
            "response for {url} exceeds limit of {max_bytes} bytes"
        )));
    }
    let Some(body) = response.body() else {
        return Ok(Vec::new());
    };
    let stream_val = if url.ends_with(".gz") {
        let ctor = js_sys::Reflect::get(window, &JsValue::from_str("DecompressionStream"))
            .map_err(|error| {
                WebError::new(format!(
                    "DecompressionStream lookup failed: {}",
                    js_error(&error)
                ))
            })?;
        let ctor_fn: js_sys::Function = ctor
            .dyn_into()
            .map_err(|_| WebError::new("DecompressionStream is unavailable in this browser"))?;
        let args = js_sys::Array::of1(&JsValue::from_str("gzip"));
        let ds = js_sys::Reflect::construct(&ctor_fn, &args).map_err(|error| {
            WebError::new(format!(
                "DecompressionStream(\"gzip\") failed: {}",
                js_error(&error)
            ))
        })?;
        let pipe_through =
            js_sys::Reflect::get(&body, &JsValue::from_str("pipeThrough")).map_err(|error| {
                WebError::new(format!("pipeThrough lookup failed: {}", js_error(&error)))
            })?;
        let pipe_fn: js_sys::Function = pipe_through
            .dyn_into()
            .map_err(|_| WebError::new("ReadableStream.pipeThrough is unavailable"))?;
        pipe_fn.call1(&body, &ds).map_err(|error| {
            WebError::new(format!(
                "gzip decompression failed for {url}: {}",
                js_error(&error)
            ))
        })?
    } else {
        body.into()
    };
    let get_reader = js_sys::Reflect::get(&stream_val, &JsValue::from_str("getReader"))
        .map_err(|error| WebError::new(format!("getReader lookup failed: {}", js_error(&error))))?;
    let get_reader_fn: js_sys::Function = get_reader
        .dyn_into()
        .map_err(|_| WebError::new(format!("fetch {url} returned an unsupported stream")))?;
    let reader: web_sys::ReadableStreamDefaultReader = get_reader_fn
        .call0(&stream_val)
        .map_err(|error| {
            WebError::new(format!("getReader failed for {url}: {}", js_error(&error)))
        })?
        .dyn_into()
        .map_err(|_| WebError::new(format!("fetch {url} returned an unsupported stream reader")))?;
    let mut bytes = Vec::new();
    loop {
        let result = JsFuture::from(reader.read())
            .await
            .map_err(|error| WebError::new(format!("read {url} failed: {}", js_error(&error))))?;
        let done = js_sys::Reflect::get(&result, &JsValue::from_str("done"))
            .map_err(|error| WebError::new(format!("read {url} failed: {}", js_error(&error))))?
            .as_bool()
            .unwrap_or(false);
        if done {
            break;
        }
        let value = js_sys::Reflect::get(&result, &JsValue::from_str("value"))
            .map_err(|error| WebError::new(format!("read {url} failed: {}", js_error(&error))))?;
        let array: js_sys::Uint8Array = value
            .dyn_into()
            .map_err(|_| WebError::new(format!("read {url} returned a non-binary chunk")))?;
        let len = array.length() as usize;
        let total = bytes.len().checked_add(len).ok_or_else(|| {
            WebError::new(format!(
                "response for {url} exceeds limit of {max_bytes} bytes"
            ))
        })?;
        if total > max_bytes {
            let _ = reader.cancel();
            return Err(WebError::new(format!(
                "response for {url} exceeds limit of {max_bytes} bytes"
            )));
        }
        let start = bytes.len();
        bytes.resize(total, 0);
        array.copy_to(&mut bytes[start..]);
    }
    Ok(bytes)
}

fn js_error(error: &wasm_bindgen::JsValue) -> String {
    error.as_string().unwrap_or_else(|| format!("{error:?}"))
}
