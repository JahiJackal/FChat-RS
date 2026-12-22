use chrono::Local;
use fchat_storage::ShareXUploaderConfig;
use std::collections::BTreeMap;
use std::path::Path;

/// ShareX `Body` mode for custom uploaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareXBodyType {
    MultipartFormData,
    Binary,
    FormURLEncoded,
    Json,
    None,
}

impl ShareXBodyType {
    /// Resolve the ShareX `Body` setting (case-insensitive).
    ///
    /// If `body` is empty (e.g. an older saved config imported before `Body` was persisted),
    /// a `PUT` request that explicitly specifies `Content-Type: application/octet-stream`
    /// is inferred as `Binary`; all other empty values default to `MultipartFormData`.
    pub fn from_config(
        body: &str,
        method: &reqwest::Method,
        headers: &BTreeMap<String, String>,
    ) -> Self {
        match body.trim().to_ascii_lowercase().as_str() {
            "binary" => Self::Binary,
            "multipartformdata" | "multipart/form-data" => Self::MultipartFormData,
            "formurlencoded" | "application/x-www-form-urlencoded" => Self::FormURLEncoded,
            "json" | "application/json" => Self::Json,
            "none" => Self::None,
            "" => {
                let has_octet_stream = headers.iter().any(|(k, v)| {
                    k.eq_ignore_ascii_case("content-type")
                        && v.to_ascii_lowercase().contains("octet-stream")
                });
                if *method == reqwest::Method::PUT && has_octet_stream {
                    Self::Binary
                } else {
                    Self::MultipartFormData
                }
            }
            _ => Self::MultipartFormData,
        }
    }
}

/// Per-upload values shared across `RequestURL`, `Parameters`, `Headers`, `Arguments`,
/// `Data`, and `URL` template expansion.
#[derive(Debug, Clone)]
pub struct SxcuTemplateContext {
    pub filename: String,
    pub filename_without_ext: String,
    pub ext: String,
    pub mime: String,
    pub uuid: String,
    pub unix_timestamp: String,
    pub date: String,
}

impl SxcuTemplateContext {
    pub fn new(filename: &str, mime: &str) -> Self {
        let path = Path::new(filename);
        let filename_without_ext = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(filename)
            .to_string();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let now = Local::now();
        Self {
            filename: filename.to_string(),
            filename_without_ext,
            ext,
            mime: mime.to_string(),
            uuid: uuid::Uuid::new_v4().to_string(),
            unix_timestamp: now.timestamp().to_string(),
            date: now.format("%Y-%m-%d").to_string(),
        }
    }
}

pub fn parse_sxcu(json_str: &str) -> Result<ShareXUploaderConfig, String> {
    let cfg: ShareXUploaderConfig =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid .sxcu JSON: {e}"))?;
    if cfg.request_url.trim().is_empty() {
        return Err("Missing 'RequestURL' in .sxcu configuration.".into());
    }
    Ok(cfg)
}

pub fn json_value_to_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Percent-encode a single URL path segment or query value (RFC 3986 unreserved chars stay literal).
pub fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Expand request-time ShareX variables (`{filename}`, `$filename$`, `{filename_without_ext}`,
/// `{ext}`, `{uuid}`, `{unix}`, `{date}`, `{random:a|b|c}`, `{alphanumeric:N}`, `{hex:N}`).
///
/// Response-time variables (`{response}`, `{json:...}`, `{header:...}`) are preserved untouched.
pub fn expand_request_template(
    template: &str,
    ctx: &SxcuTemplateContext,
    url_encode_values: bool,
) -> String {
    let encode = |val: &str| -> String {
        if url_encode_values {
            percent_encode_component(val)
        } else {
            val.to_string()
        }
    };

    let filename_val = encode(&ctx.filename);
    let stem_val = encode(&ctx.filename_without_ext);
    let ext_val = encode(&ctx.ext);

    let mut result = template
        .replace("{filename}", &filename_val)
        .replace("$filename$", &filename_val)
        .replace("{filename_without_ext}", &stem_val)
        .replace("$filename_without_ext$", &stem_val)
        .replace("{ext}", &ext_val)
        .replace("{extension}", &ext_val)
        .replace("$ext$", &ext_val)
        .replace("{mime}", &ctx.mime)
        .replace("{uuid}", &ctx.uuid)
        .replace("{guid}", &ctx.uuid)
        .replace("{unix}", &ctx.unix_timestamp)
        .replace("{date}", &ctx.date);

    result = expand_parameterized_token(&result, "{random:", '}', |spec| {
        let choices: Vec<&str> = spec.split('|').filter(|s| !s.is_empty()).collect();
        if choices.is_empty() {
            String::new()
        } else {
            let idx = (uuid::Uuid::new_v4().as_u128() as usize) % choices.len();
            encode(choices[idx])
        }
    });

    result = expand_parameterized_token(&result, "{alphanumeric:", '}', |spec| {
        let len = spec.trim().parse::<usize>().unwrap_or(8).min(64);
        random_from_alphabet(
            len,
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
        )
    });

    result = expand_parameterized_token(&result, "{hex:", '}', |spec| {
        let len = spec.trim().parse::<usize>().unwrap_or(8).min(64);
        random_from_alphabet(len, b"0123456789abcdef")
    });

    result
}

fn expand_parameterized_token<F>(input: &str, prefix: &str, suffix: char, mut gen: F) -> String
where
    F: FnMut(&str) -> String,
{
    let mut out = input.to_string();
    while let Some(start) = out.find(prefix) {
        let rest = &out[start + prefix.len()..];
        let Some(end_rel) = rest.find(suffix) else {
            break;
        };
        let arg = rest[..end_rel].to_string();
        let replacement = gen(&arg);
        out.replace_range(start..start + prefix.len() + end_rel + suffix.len_utf8(), &replacement);
    }
    out
}

fn random_from_alphabet(len: usize, alphabet: &[u8]) -> String {
    let mut out = String::with_capacity(len);
    let mut entropy = Vec::with_capacity(len);
    while entropy.len() < len {
        entropy.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    }
    for b in entropy.into_iter().take(len) {
        out.push(alphabet[(b as usize) % alphabet.len()] as char);
    }
    out
}

/// Expand `RequestURL` and append any ShareX `Parameters` as URL-encoded query arguments.
pub fn build_request_url(
    base_url: &str,
    parameters: &BTreeMap<String, serde_json::Value>,
    ctx: &SxcuTemplateContext,
) -> String {
    let mut url = expand_request_template(base_url.trim(), ctx, true);
    if !parameters.is_empty() {
        let mut sep = if url.contains('?') { '&' } else { '?' };
        for (k, v) in parameters {
            let raw_val = json_value_to_string(v);
            let expanded_val = expand_request_template(&raw_val, ctx, false);
            url.push(sep);
            url.push_str(&percent_encode_component(k));
            url.push('=');
            url.push_str(&percent_encode_component(&expanded_val));
            sep = '&';
        }
    }
    url
}

pub fn build_multipart_body(
    boundary: &str,
    fields: &[(String, String)],
    file_field: &str,
    filename: &str,
    mime: &str,
    file_bytes: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(file_bytes.len() + 512);
    let safe_filename = filename.replace('"', "_").replace(['\r', '\n'], "");

    for (k, v) in fields {
        let safe_k = k.replace('"', "_").replace(['\r', '\n'], "");
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{safe_k}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(v.as_bytes());
        body.extend_from_slice(b"\r\n");
    }

    let safe_file_field = file_field.replace('"', "_").replace(['\r', '\n'], "");
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{safe_file_field}\"; filename=\"{safe_filename}\"\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

pub fn build_form_urlencoded_body(fields: &[(String, String)]) -> Vec<u8> {
    let encoded: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode_component(k), percent_encode_component(v)))
        .collect();
    encoded.join("&").into_bytes()
}

fn lookup_json_path<'a>(root: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let normalized = path.replace('[', ".").replace(']', "");
    let mut cur = root;
    for part in normalized.split('.').filter(|p| !p.is_empty()) {
        match cur {
            serde_json::Value::Object(map) => {
                cur = map.get(part)?;
            }
            serde_json::Value::Array(arr) => {
                let idx: usize = part.parse().ok()?;
                cur = arr.get(idx)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

/// Resolve the final public URL from a ShareX `URL` pattern, HTTP response body,
/// HTTP response headers, and request template context (`{filename}`, etc.).
pub fn expand_response_url(
    url_pattern: &str,
    response_text: &str,
    response_headers: &reqwest::header::HeaderMap,
    ctx: &SxcuTemplateContext,
) -> Result<String, String> {
    let trimmed = response_text.trim();
    let pattern = url_pattern.trim();

    if !pattern.is_empty() {
        let mut result = expand_request_template(pattern, ctx, true)
            .replace("$response$", trimmed)
            .replace("{response}", trimmed);

        if result.contains("$header:") || result.contains("{header:") {
            result = expand_header_tokens(&result, "$header:", '$', response_headers);
            result = expand_header_tokens(&result, "{header:", '}', response_headers);
        }

        if result.contains("$json:") || result.contains("{json:") {
            let parsed: serde_json::Value = serde_json::from_str(trimmed)
                .map_err(|e| format!("Expected JSON response for URL pattern '{pattern}': {e}"))?;

            while let Some(start) = result.find("$json:") {
                let rest = &result[start + 6..];
                let Some(end_rel) = rest.find('$') else {
                    break;
                };
                let path = &rest[..end_rel];
                let val = lookup_json_path(&parsed, path)
                    .ok_or_else(|| format!("JSON path '{path}' not found in response"))?;
                let replacement = json_value_to_string(val);
                result.replace_range(start..start + 6 + end_rel + 1, &replacement);
            }

            while let Some(start) = result.find("{json:") {
                let rest = &result[start + 6..];
                let Some(end_rel) = rest.find('}') else {
                    break;
                };
                let path = &rest[..end_rel];
                let val = lookup_json_path(&parsed, path)
                    .ok_or_else(|| format!("JSON path '{path}' not found in response"))?;
                let replacement = json_value_to_string(val);
                result.replace_range(start..start + 6 + end_rel + 1, &replacement);
            }
        }

        let final_url = result.trim();
        if final_url.starts_with("http://") || final_url.starts_with("https://") {
            return Ok(final_url.to_string());
        }
        return Err(format!(
            "Resolved URL '{final_url}' does not start with http(s)://"
        ));
    }

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Ok(trimmed.to_string());
    }

    Err(format!(
        "Uploader returned unexpected response: {}",
        trimmed.chars().take(160).collect::<String>()
    ))
}

fn expand_header_tokens(
    input: &str,
    prefix: &str,
    suffix: char,
    headers: &reqwest::header::HeaderMap,
) -> String {
    let mut out = input.to_string();
    while let Some(start) = out.find(prefix) {
        let rest = &out[start + prefix.len()..];
        let Some(end_rel) = rest.find(suffix) else {
            break;
        };
        let name = rest[..end_rel].trim();
        let val = headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        out.replace_range(start..start + prefix.len() + end_rel + suffix.len_utf8(), &val);
    }
    out
}

/// Extract the final URL from a host response using ShareX `$json:...$` / `{json:...}`
/// / `$response$` patterns, or falling back to a plain-text HTTP(S) response.
#[cfg(test)]
pub fn extract_sharex_url(url_pattern: &str, response_text: &str) -> Result<String, String> {
    let empty_ctx = SxcuTemplateContext::new("", "application/octet-stream");
    expand_response_url(
        url_pattern,
        response_text,
        &reqwest::header::HeaderMap::new(),
        &empty_ctx,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sxcu_and_extract_json_patterns() {
        let sxcu = r#"{
            "Version": "15.0.0",
            "Name": "ImgChest Custom",
            "DestinationType": "ImageUploader",
            "RequestMethod": "POST",
            "RequestURL": "https://api.imgchest.com/v1/post",
            "Headers": { "Authorization": "Bearer secret" },
            "Arguments": { "privacy": "hidden", "empty_arg": null },
            "FileFormName": "images[]",
            "URL": "$json:data.images[0].link$"
        }"#;
        let cfg = parse_sxcu(sxcu).expect("parse sxcu");
        assert_eq!(cfg.display_name(), "ImgChest Custom");
        assert_eq!(cfg.file_form_name, "images[]");
        assert_eq!(
            ShareXBodyType::from_config(&cfg.body, &reqwest::Method::POST, &cfg.headers),
            ShareXBodyType::MultipartFormData
        );

        let resp = r#"{"data":{"images":[{"link":"https://cdn.imgchest.com/files/abc123.png"}]}}"#;
        let url = extract_sharex_url(&cfg.url_pattern, resp).expect("extract $json");
        assert_eq!(url, "https://cdn.imgchest.com/files/abc123.png");

        let brace =
            extract_sharex_url("{json:data.images[0].link}", resp).expect("extract {json}");
        assert_eq!(brace, "https://cdn.imgchest.com/files/abc123.png");

        let plain =
            extract_sharex_url("", "https://files.catbox.moe/xyz987.jpg\n").expect("plain");
        assert_eq!(plain, "https://files.catbox.moe/xyz987.jpg");
    }

    #[test]
    fn test_bunny_binary_put_and_filename_templates() {
        let sxcu = r#"{
            "Version": "16.0.0",
            "Name": "Bunny.net Storage",
            "DestinationType": "ImageUploader, TextUploader, FileUploader",
            "RequestMethod": "PUT",
            "RequestURL": "https://ny.storage.bunnycdn.com/example-zone/{filename}",
            "Headers": {
                "AccessKey": "dummy-test-key",
                "Content-Type": "application/octet-stream"
            },
            "Body": "Binary",
            "URL": "https://example.b-cdn.net/{filename}"
        }"#;
        let cfg = parse_sxcu(sxcu).expect("parse bunny sxcu");
        assert_eq!(cfg.request_method, "PUT");
        assert_eq!(cfg.body, "Binary");

        let method = reqwest::Method::PUT;
        assert_eq!(
            ShareXBodyType::from_config(&cfg.body, &method, &cfg.headers),
            ShareXBodyType::Binary
        );

        let ctx = SxcuTemplateContext::new("my cool pic.png", "image/png");
        let req_url = build_request_url(&cfg.request_url, &cfg.parameters, &ctx);
        assert_eq!(
            req_url,
            "https://ny.storage.bunnycdn.com/example-zone/my%20cool%20pic.png"
        );

        let final_url = expand_response_url(
            &cfg.url_pattern,
            r#"{"HttpCode":201,"Message":"File uploaded."}"#,
            &reqwest::header::HeaderMap::new(),
            &ctx,
        )
        .expect("expand bunny URL");
        assert_eq!(final_url, "https://example.b-cdn.net/my%20cool%20pic.png");
    }

    #[test]
    fn test_legacy_saved_bunny_infers_binary_when_body_empty() {
        let mut headers = BTreeMap::new();
        headers.insert("Content-Type".into(), "application/octet-stream".into());
        assert_eq!(
            ShareXBodyType::from_config("", &reqwest::Method::PUT, &headers),
            ShareXBodyType::Binary
        );
        assert_eq!(
            ShareXBodyType::from_config("", &reqwest::Method::POST, &BTreeMap::new()),
            ShareXBodyType::MultipartFormData
        );
    }

    #[test]
    fn test_template_variables_and_parameters() {
        let ctx = SxcuTemplateContext::new("avatar.webp", "image/webp");
        assert_eq!(
            expand_request_template("{filename_without_ext}.{ext}", &ctx, false),
            "avatar.webp"
        );
        assert_eq!(
            expand_request_template("$filename$", &ctx, true),
            "avatar.webp"
        );
        let rand_choice = expand_request_template("{random:alpha|beta}", &ctx, false);
        assert!(rand_choice == "alpha" || rand_choice == "beta");

        let alnum = expand_request_template("{alphanumeric:12}", &ctx, false);
        assert_eq!(alnum.len(), 12);
        assert!(alnum.chars().all(|c| c.is_ascii_alphanumeric()));

        let mut params = BTreeMap::new();
        params.insert("name".into(), serde_json::json!("{filename}"));
        let url = build_request_url("https://upload.example.com/put", &params, &ctx);
        assert_eq!(url, "https://upload.example.com/put?name=avatar.webp");
    }

    #[test]
    fn test_header_token_expansion() {
        let ctx = SxcuTemplateContext::new("img.png", "image/png");
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            "Location",
            reqwest::header::HeaderValue::from_static("https://cdn.example.com/img.png"),
        );
        let url = expand_response_url("{header:Location}", "", &headers, &ctx)
            .expect("header token");
        assert_eq!(url, "https://cdn.example.com/img.png");
    }

    #[test]
    fn test_multipart_body() {
        let body = build_multipart_body(
            "BOUND",
            &[("reqtype".into(), "fileupload".into())],
            "fileToUpload",
            "test.png",
            "image/png",
            b"PNGDATA",
        );
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("--BOUND\r\n"));
        assert!(text.contains("name=\"reqtype\""));
        assert!(text.contains("filename=\"test.png\""));
        assert!(text.contains("--BOUND--\r\n"));
    }
}
