//! Public publisher feed transport. DNS answers are validated by the resolver
//! that supplies addresses directly to the TLS client.
use std::{
    io::{self, Read},
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
    time::{Duration, Instant},
};

use reqwest::{
    Url,
    blocking::Client,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{
        AUTHORIZATION, ETAG, HeaderValue, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED,
        RETRY_AFTER,
    },
};

use crate::{BudgetScope, Error, pacing::Pacer};

const MAX_BYTES: u64 = 512 * 1024;

#[derive(Default)]
pub struct FeedValidators {
    etag: Option<HeaderValue>,
    last_modified: Option<HeaderValue>,
}

pub enum FeedReply {
    Updated(Vec<u8>, FeedValidators),
    NotModified,
}

pub struct FeedClient {
    http: Client,
    pacer: Pacer,
    halted: bool,
}

pub fn valid_feed_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.domain().is_some_and(|host| {
            host.trim_end_matches('.').contains('.')
                && !host.trim_end_matches('.').ends_with(".localhost")
        })
}

fn public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    // Reject special-use ranges, including carrier NAT, benchmark and documentation.
    !matches!(
        (a, b, c),
        (0 | 10 | 127 | 224..=255, _, _)
            | (100, 64..=127, _)
            | (169, 254, _)
            | (172, 16..=31, _)
            | (192, 0, 0 | 2)
            | (192, 88, 99)
            | (192, 168, _)
            | (198, 18 | 19, _)
            | (198, 51, 100)
            | (203, 0, 113)
    )
}

struct PublisherDns;

impl Resolve for PublisherDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let answers = tokio::net::lookup_host((name.as_str(), 443)).await?;
            // Only public IPv4 addresses can be returned. No second lookup is
            // performed by the client, even if the publisher changes its DNS.
            let addresses: Vec<_> = answers
                .filter(|address| matches!(address.ip(), IpAddr::V4(ip) if public_ipv4(ip)))
                .collect();
            if addresses.is_empty() {
                return Err(io::Error::other("publisher DNS has no permitted address").into());
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

impl FeedClient {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            http: Client::builder()
                .https_only(true)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .connect_timeout(Duration::from_secs(3))
                .timeout(Duration::from_secs(8))
                .dns_resolver(Arc::new(PublisherDns))
                .user_agent("glitch research feed reader")
                .build()?,
            pacer: Pacer::shared_file("publisher-feed-rate-limit.json")?,
            halted: false,
        })
    }

    pub fn get(
        &mut self,
        url: &Url,
        validators: &FeedValidators,
        scope: &mut BudgetScope<'_>,
    ) -> Result<FeedReply, Error> {
        self.request(url, validators, scope, None)
    }

    /// Make a single guarded request with an operator-approved Authorization header.
    pub fn get_authorized(
        &mut self,
        url: &Url,
        scope: &mut BudgetScope<'_>,
        authorization: HeaderValue,
    ) -> Result<FeedReply, Error> {
        self.request(url, &FeedValidators::default(), scope, Some(authorization))
    }

    fn request(
        &mut self,
        url: &Url,
        validators: &FeedValidators,
        scope: &mut BudgetScope<'_>,
        authorization: Option<HeaderValue>,
    ) -> Result<FeedReply, Error> {
        if self.halted {
            return Err(Error::RateLimited);
        }
        if !valid_feed_url(url) {
            return Err(Error::InvalidFeedUrl);
        }
        self.pacer
            .admit_before(1, scope, Some(Instant::now() + Duration::from_secs(2)))?;
        let mut request = self.http.get(url.clone());
        if let Some(mut value) = authorization {
            value.set_sensitive(true);
            request = request.header(AUTHORIZATION, value);
        }
        if let Some(value) = &validators.etag {
            request = request.header(IF_NONE_MATCH, value.clone());
        }
        if let Some(value) = &validators.last_modified {
            request = request.header(IF_MODIFIED_SINCE, value.clone());
        }
        let response = request.send()?;
        match response.status().as_u16() {
            429 => {
                self.halted = true;
                self.pacer.cooldown(
                    response
                        .headers()
                        .get(RETRY_AFTER)
                        .map(|value| value.to_str().unwrap_or("")),
                )?;
                return Err(Error::RateLimited);
            }
            304 => return Ok(FeedReply::NotModified),
            200 => {}
            status => return Err(Error::HttpStatus(status)),
        }
        let headers = response.headers();
        let validator = |name| {
            headers
                .get(name)
                .filter(|value| value.len() <= 512)
                .cloned()
        };
        let validators = FeedValidators {
            etag: validator(ETAG),
            last_modified: validator(LAST_MODIFIED),
        };
        let mut bytes = Vec::new();
        response
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(Error::ResponseRead)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::ResponseTooLarge);
        }
        Ok(FeedReply::Updated(bytes, validators))
    }

    pub fn halted(&self) -> bool {
        self.halted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publisher_urls_and_dns_allow_only_public_https() -> Result<(), Box<dyn std::error::Error>> {
        for url in [
            "http://example.com",
            "https://127.0.0.1",
            "https://[::1]",
            "https://user@example.com",
            "https://example.com:8443",
            "https://localhost",
        ] {
            assert!(!valid_feed_url(&Url::parse(url)?));
        }
        assert!(valid_feed_url(&Url::parse("https://example.com/news.xml")?));
        for ip in [
            "10.0.0.1",
            "100.64.0.1",
            "127.1.0.1",
            "169.254.169.254",
            "192.168.9.9",
            "198.19.0.1",
            "224.1.0.1",
        ] {
            assert!(!public_ipv4(ip.parse()?));
        }
        assert!(public_ipv4("93.184.215.14".parse()?));
        Ok(())
    }
}
