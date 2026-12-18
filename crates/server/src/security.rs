//! Request checks. Background: any web page open in the user's browser can send
//! requests to `127.0.0.1`. We therefore check
//! * `Host` on every request (blocks DNS-rebinding: evil.com resolving to 127.0.0.1),
//! * `Origin` on WebSocket upgrades and `/api/*` (cross-site pages -> 403),
//! * `Content-Type: application/json` or `X-Overlay-Action` on POST (an HTML
//!   form can only send "simple" content types and no custom headers),
//! * an optional token (`X-Overlay-Token`, `Authorization: Bearer`, `?token=`).

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// Header that marks a script/Stream-Deck request as intentional (alternative to JSON content type).
pub const ACTION_HEADER: &str = "x-overlay-action";
pub const TOKEN_HEADER: &str = "x-overlay-token";

#[derive(Clone, Debug)]
pub struct Security {
    pub port: u16,
    pub token: Option<String>,
}

fn reject(status: StatusCode, msg: &'static str) -> Response {
    (status, axum::Json(serde_json::json!({ "ok": false, "error": msg }))).into_response()
}

impl Security {
    fn allowed_authorities(&self) -> [String; 2] {
        [format!("127.0.0.1:{}", self.port), format!("localhost:{}", self.port)]
    }

    /// `Host` must be `127.0.0.1:<port>` or `localhost:<port>`.
    pub fn check_host(&self, headers: &HeaderMap) -> Result<(), Response> {
        let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
        let ok = self.allowed_authorities().iter().any(|a| a.eq_ignore_ascii_case(host.trim()));
        if ok { Ok(()) } else { Err(reject(StatusCode::FORBIDDEN, "forbidden host")) }
    }

    /// No `Origin` (curl, Stream Deck, OBS) or our own origin. Everything else
    /// (other sites, `null` from file:// or sandboxed frames) -> 403.
    pub fn check_origin(&self, headers: &HeaderMap) -> Result<(), Response> {
        let Some(origin) = headers.get(header::ORIGIN) else {
            return Ok(());
        };
        let origin = origin.to_str().unwrap_or("");
        let ok = self
            .allowed_authorities()
            .iter()
            .any(|a| origin.eq_ignore_ascii_case(&format!("http://{a}")));
        if ok { Ok(()) } else { Err(reject(StatusCode::FORBIDDEN, "forbidden origin")) }
    }

    /// POST must carry `Content-Type: application/json` or the `X-Overlay-Action` header.
    pub fn check_post_marker(&self, headers: &HeaderMap) -> Result<(), Response> {
        let json = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|ct| {
                ct.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/json")
            })
            .unwrap_or(false);
        if json || headers.contains_key(ACTION_HEADER) {
            Ok(())
        } else {
            Err(reject(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "use Content-Type: application/json or header X-Overlay-Action: 1",
            ))
        }
    }

    /// Token check (only if a token is configured).
    pub fn check_token(&self, headers: &HeaderMap, query_token: Option<&str>) -> Result<(), Response> {
        let Some(expected) = self.token.as_deref() else {
            return Ok(());
        };
        let from_header = headers.get(TOKEN_HEADER).and_then(|v| v.to_str().ok());
        let from_bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        let given = from_header.or(from_bearer).or(query_token);
        match given {
            Some(t) if constant_time_eq(t.as_bytes(), expected.as_bytes()) => Ok(()),
            _ => Err(reject(StatusCode::UNAUTHORIZED, "missing or wrong token")),
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn sec(token: Option<&str>) -> Security {
        Security { port: 4000, token: token.map(Into::into) }
    }

    fn h(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut m = HeaderMap::new();
        for (k, v) in pairs {
            m.insert(*k, HeaderValue::from_static(v));
        }
        m
    }

    #[test]
    fn host() {
        let s = sec(None);
        assert!(s.check_host(&h(&[("host", "127.0.0.1:4000")])).is_ok());
        assert!(s.check_host(&h(&[("host", "LOCALHOST:4000")])).is_ok());
        assert!(s.check_host(&h(&[("host", "evil.example:4000")])).is_err());
        assert!(s.check_host(&h(&[("host", "127.0.0.1:4001")])).is_err());
        assert!(s.check_host(&h(&[])).is_err());
    }

    #[test]
    fn origin() {
        let s = sec(None);
        assert!(s.check_origin(&h(&[])).is_ok());
        assert!(s.check_origin(&h(&[("origin", "http://127.0.0.1:4000")])).is_ok());
        assert!(s.check_origin(&h(&[("origin", "http://localhost:4000")])).is_ok());
        assert!(s.check_origin(&h(&[("origin", "null")])).is_err());
        assert!(s.check_origin(&h(&[("origin", "https://evil.example")])).is_err());
        assert!(s.check_origin(&h(&[("origin", "http://127.0.0.1:4001")])).is_err());
        assert!(s.check_origin(&h(&[("origin", "http://127.0.0.1:4000.evil.example")])).is_err());
    }

    #[test]
    fn post_marker() {
        let s = sec(None);
        assert!(s.check_post_marker(&h(&[("content-type", "application/json")])).is_ok());
        assert!(s.check_post_marker(&h(&[("content-type", "Application/JSON; charset=utf-8")])).is_ok());
        assert!(s.check_post_marker(&h(&[("x-overlay-action", "1")])).is_ok());
        assert!(s.check_post_marker(&h(&[("content-type", "text/plain")])).is_err());
        assert!(s.check_post_marker(&h(&[("content-type", "application/x-www-form-urlencoded")])).is_err());
        assert!(s.check_post_marker(&h(&[("content-type", "multipart/form-data")])).is_err());
        assert!(s.check_post_marker(&h(&[])).is_err());
    }

    #[test]
    fn token() {
        assert!(sec(None).check_token(&h(&[]), None).is_ok());
        let s = sec(Some("s3cret"));
        assert!(s.check_token(&h(&[]), None).is_err());
        assert!(s.check_token(&h(&[]), Some("wrong")).is_err());
        assert!(s.check_token(&h(&[]), Some("s3cret")).is_ok());
        assert!(s.check_token(&h(&[("x-overlay-token", "s3cret")]), None).is_ok());
        assert!(s.check_token(&h(&[("authorization", "Bearer s3cret")]), None).is_ok());
        assert!(s.check_token(&h(&[("authorization", "Bearer s3cre")]), None).is_err());
    }
}
