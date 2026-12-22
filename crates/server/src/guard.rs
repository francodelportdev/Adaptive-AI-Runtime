use std::net::IpAddr;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;

// What a request must look like to reach the API, checked before the key
#[derive(Debug, Clone)]
pub struct Guard {
    // Host names a request may address: loopback names, plus the address the API listens on
    hosts: Vec<String>,
    // Listening on every interface with a key: any name may reach it, the key protects it
    any_host: bool,
    // Browser origins allowed by CORS; other pages are refused even for simple requests
    origins: Vec<String>,
}

impl Guard {
    pub fn new(host: IpAddr, has_key: bool, origins: &[String]) -> Self {
        let mut hosts: Vec<String> = ["localhost", "127.0.0.1", "[::1]"].map(String::from).into();
        if !host.is_unspecified() {
            hosts.push(match host {
                IpAddr::V4(v4) => v4.to_string(),
                IpAddr::V6(v6) => format!("[{v6}]"),
            });
        }
        Self {
            hosts,
            any_host: host.is_unspecified() && has_key,
            origins: origins
                .iter()
                .map(|o| o.trim_end_matches('/').to_ascii_lowercase())
                .collect(),
        }
    }

    // DNS rebinding points an attacker's domain at 127.0.0.1; the browser then sends that
    // domain as Host, which is refused here
    fn host_allowed(&self, headers: &HeaderMap) -> bool {
        if self.any_host {
            return true;
        }
        let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
            return false;
        };
        let host = host.to_ascii_lowercase();
        let name = match host.rsplit_once(':') {
            // "[::1]:8765" or "localhost:8765"; a bare "[::1]" has no port after the bracket
            Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
                name.to_owned()
            }
            _ => host,
        };
        self.hosts.contains(&name)
    }

    // Browsers send Origin on cross-site requests, including the "simple" ones that skip the
    // CORS preflight, such as a form or a text/plain POST
    fn origin_allowed(&self, headers: &HeaderMap) -> bool {
        match headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
            None => true,
            Some(origin) => {
                let origin = origin.trim_end_matches('/').to_ascii_lowercase();
                self.origins.contains(&origin)
            }
        }
    }
}

// Every POST takes JSON: a browser cannot send it to another site without a preflight
fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
}

pub async fn check(State(guard): State<Guard>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    if !guard.host_allowed(headers) {
        return ApiError::forbidden("invalid_host", "The Host header is not this API's address.")
            .into_response();
    }
    if !guard.origin_allowed(headers) {
        return ApiError::forbidden(
            "origin_not_allowed",
            "This browser origin is not allowed. Add it with --cors-origin.",
        )
        .into_response();
    }
    if request.method() == Method::POST && !is_json(headers) {
        return ApiError::unsupported_media_type().into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use axum::http::HeaderValue;

    use super::*;

    fn headers(pairs: &[(header::HeaderName, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(name.clone(), HeaderValue::from_str(value).expect("value"));
        }
        map
    }

    #[test]
    fn accepts_only_loopback_names_and_the_listening_address() {
        let guard = Guard::new(IpAddr::V4(Ipv4Addr::LOCALHOST), false, &[]);
        for host in [
            "localhost:8765",
            "127.0.0.1:8765",
            "[::1]:8765",
            "LOCALHOST",
            "127.0.0.1",
        ] {
            assert!(
                guard.host_allowed(&headers(&[(header::HOST, host)])),
                "{host}"
            );
        }
        for host in [
            "attacker.example:8765",
            "localhost.attacker.example",
            "127.0.0.2:8765",
            "",
        ] {
            assert!(
                !guard.host_allowed(&headers(&[(header::HOST, host)])),
                "{host}"
            );
        }
        assert!(!guard.host_allowed(&HeaderMap::new()));

        let lan = Guard::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5)), true, &[]);
        assert!(lan.host_allowed(&headers(&[(header::HOST, "192.168.1.5:8765")])));
        assert!(!lan.host_allowed(&headers(&[(header::HOST, "printer.local:8765")])));
        let any = Guard::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), true, &[]);
        assert!(any.host_allowed(&headers(&[(header::HOST, "box.local:8765")])));
    }

    #[test]
    fn refuses_origins_that_are_not_configured() {
        let guard = Guard::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            false,
            &["http://localhost:3000/".into()],
        );
        assert!(guard.origin_allowed(&HeaderMap::new()));
        assert!(guard.origin_allowed(&headers(&[(header::ORIGIN, "http://localhost:3000")])));
        for origin in ["http://evil.example", "null", "http://localhost:3001"] {
            assert!(
                !guard.origin_allowed(&headers(&[(header::ORIGIN, origin)])),
                "{origin}"
            );
        }
    }

    #[test]
    fn recognizes_json_content_types() {
        let json = |value: &str| is_json(&headers(&[(header::CONTENT_TYPE, value)]));
        assert!(json("application/json"));
        assert!(json("application/json; charset=utf-8"));
        assert!(!json("text/plain"));
        assert!(!json("application/x-www-form-urlencoded"));
        assert!(!is_json(&HeaderMap::new()));
    }
}
