//! Optional public shortening, planned in core without network authority.
//! https://is.gd/apishorteningreference.php
//! https://v.gd/apishorteningreference.php
use serde::{Deserialize, Serialize};
use url::Url;
pub const MAX_INPUT: usize = 2000;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Disabled,
    #[default]
    IsGd,
    VGd,
}
impl Provider {
    pub fn host(self) -> Option<&'static str> {
        match self {
            Self::Disabled => None,
            Self::IsGd => Some("is.gd"),
            Self::VGd => Some("v.gd"),
        }
    }
}
pub fn request(provider: Provider, text: &str) -> Result<(String, Url), String> {
    let host = provider.host().ok_or("URL shortening is disabled")?;
    let text = crate::safe_http_url(text)?;
    if text.len() > MAX_INPUT {
        return Err("URL too long".into());
    }
    let mut url = Url::parse(&format!("https://{host}/create.php")).map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("format", "simple")
        .append_pair("url", &text);
    Ok((text, url))
}
pub fn response(provider: Provider, value: &str) -> Result<String, String> {
    let host = provider.host().ok_or("URL shortening is disabled")?;
    let url = Url::parse(&crate::safe_http_url(value.trim())?)
        .map_err(|_| "Invalid shortener response")?;
    let code = url.path().strip_prefix('/').unwrap_or("");
    if url.scheme() != "https"
        || url.host_str() != Some(host)
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || code.is_empty()
        || code.len() > 64
        || !code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err("Unexpected shortener response".into());
    }
    Ok(url.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_provider_has_no_request_or_response() {
        assert!(request(Provider::Disabled, "https://example.org").is_err());
        assert!(response(Provider::Disabled, "https://is.gd/abc").is_err());
    }
    #[test]
    fn requests_use_fixed_origins_and_encode_input() {
        for provider in [Provider::IsGd, Provider::VGd] {
            let (text, url) =
                request(provider, "https://example.org/?q=a%26b&x=2#fragment").unwrap();
            assert_eq!(url.host_str(), provider.host());
            assert_eq!(url.path(), "/create.php");
            let pairs: Vec<_> = url.query_pairs().into_owned().collect();
            let expected: Vec<(String, String)> =
                vec![("format".into(), "simple".into()), ("url".into(), text)];
            assert_eq!(pairs, expected);
            assert!(request(provider, "file:///C:/test").is_err());
            assert!(request(
                provider,
                &format!("https://example.org/{}", "a".repeat(2000))
            )
            .is_err());
        }
    }
    #[test]
    fn responses_are_bound_to_the_selected_provider() {
        for (provider, host, other) in [
            (Provider::IsGd, "is.gd", "v.gd"),
            (Provider::VGd, "v.gd", "is.gd"),
        ] {
            assert_eq!(
                response(provider, &format!("https://{host}/Ab_12\n")).unwrap(),
                format!("https://{host}/Ab_12")
            );
            assert!(response(provider, &format!("https://{other}/Ab12")).is_err());
            for suffix in ["", "a/b", "a?x=1", "a#b", "%61", "a-b"] {
                assert!(response(provider, &format!("https://{host}/{suffix}")).is_err());
            }
            for url in [
                format!("http://{host}/abc"),
                format!("https://{host}:444/abc"),
                format!("https://{host}.evil.test/abc"),
                format!("https://user@{host}/abc"),
            ] {
                assert!(response(provider, &url).is_err());
            }
        }
    }
    #[test]
    fn persisted_names_and_legacy_default_are_stable() {
        assert_eq!(serde_json::to_string(&Provider::IsGd).unwrap(), "\"is_gd\"");
        assert_eq!(serde_json::to_string(&Provider::VGd).unwrap(), "\"v_gd\"");
        assert_eq!(
            serde_json::from_str::<crate::settings::Settings>("{}")
                .unwrap()
                .shortener,
            Provider::IsGd
        );
    }
}
