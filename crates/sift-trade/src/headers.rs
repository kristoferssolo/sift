//! Parsers for GGG's `X-Rate-Limit-*` and `Retry-After` response headers
//!
//! A response names its policy in `X-Rate-Limit-Policy` and the rules in it in
//! `X-Rate-Limit-Rules` (for example `Ip,Account`). Each rule then has
//! `X-Rate-Limit-<rule>` with `max:period:restriction` triples and
//! `X-Rate-Limit-<rule>-State` with `hits:period:active_restriction` triples.
//! Periods and restrictions are whole seconds.

use std::{str::FromStr, time::Duration};

use crate::error::HeaderError;

/// Name of the header that names a response's rate-limit policy
pub const POLICY_HEADER: &str = "X-Rate-Limit-Policy";
/// Name of the header that lists the rules of a policy
pub const RULES_HEADER: &str = "X-Rate-Limit-Rules";
/// Name of the header that carries the wait after a 429
pub const RETRY_AFTER_HEADER: &str = "Retry-After";

/// Read access to response headers by case-insensitive name
pub trait Headers {
    /// The first value of the header `name`, compared case-insensitively
    fn header(&self, name: &str) -> Option<&str>;
}

impl<K: AsRef<str>, V: AsRef<str>> Headers for [(K, V)] {
    fn header(&self, name: &str) -> Option<&str> {
        self.iter()
            .find(|(key, _)| key.as_ref().eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_ref())
    }
}

impl<K: AsRef<str>, V: AsRef<str>> Headers for Vec<(K, V)> {
    fn header(&self, name: &str) -> Option<&str> {
        self.as_slice().header(name)
    }
}

/// One advertised bucket: at most `max` hits in any `period`, or a
/// `restriction` penalty
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Limit {
    pub max: u32,
    pub period: Duration,
    pub restriction: Duration,
}

/// The server's count for one bucket at the time of a response
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct LimitState {
    pub hits: u32,
    pub period: Duration,
    /// Remaining penalty; zero when the bucket is not restricted
    pub active_restriction: Duration,
}

/// One rule of a policy (`Ip`, `Account`, `Client`) with its buckets and
/// their current state
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rule {
    pub name: String,
    pub limits: Vec<Limit>,
    pub states: Vec<LimitState>,
}

/// Everything the `X-Rate-Limit-*` headers of one response say
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateLimitHeaders {
    pub policy: String,
    pub rules: Vec<Rule>,
}

impl RateLimitHeaders {
    /// Parse the rate-limit headers of a response
    ///
    /// Returns `Ok(None)` when the response names no policy, which is normal
    /// for Cloudflare and other edge responses.
    ///
    /// # Errors
    ///
    /// Returns a [`HeaderError`] when a policy is named but its rules or
    /// triples are missing or malformed.
    pub fn parse<H: Headers + ?Sized>(headers: &H) -> Result<Option<Self>, HeaderError> {
        let Some(policy) = headers.header(POLICY_HEADER).map(str::trim) else {
            return Ok(None);
        };
        if policy.is_empty() {
            return Err(HeaderError::EmptyPolicy);
        }
        let rules = headers
            .header(RULES_HEADER)
            .ok_or_else(|| HeaderError::Missing(RULES_HEADER.to_owned()))?
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| parse_rule(headers, name))
            .collect::<Result<Vec<_>, _>>()?;
        // A policy without buckets would let every request through
        if rules.is_empty() {
            return Err(HeaderError::Empty(RULES_HEADER.to_owned()));
        }
        Ok(Some(Self {
            policy: policy.to_owned(),
            rules,
        }))
    }

    /// The longest penalty any bucket of any rule reports as active
    #[must_use]
    pub fn longest_active_restriction(&self) -> Duration {
        self.rules
            .iter()
            .flat_map(|rule| &rule.states)
            .map(|state| state.active_restriction)
            .max()
            .unwrap_or_default()
    }
}

fn parse_rule<H: Headers + ?Sized>(headers: &H, name: &str) -> Result<Rule, HeaderError> {
    let limits_header = format!("X-Rate-Limit-{name}");
    let limits: Vec<Limit> = headers
        .header(&limits_header)
        .ok_or_else(|| HeaderError::Missing(limits_header.clone()))
        .and_then(parse_list)?;
    if limits.is_empty() {
        return Err(HeaderError::Empty(limits_header));
    }
    let states = headers
        .header(&format!("{limits_header}-State"))
        .map(parse_list)
        .transpose()?
        .unwrap_or_default();
    Ok(Rule {
        name: name.to_owned(),
        limits,
        states,
    })
}

fn parse_list<T: FromStr<Err = HeaderError>>(value: &str) -> Result<Vec<T>, HeaderError> {
    value
        .split(',')
        .map(str::trim)
        .filter(|triple| !triple.is_empty())
        .map(str::parse)
        .collect()
}

fn parse_triple(value: &str) -> Result<(u32, u64, u64), HeaderError> {
    let malformed = || HeaderError::MalformedTriple(value.to_owned());
    let mut parts = value.split(':').map(str::trim);
    let (Some(first), Some(second), Some(third), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(malformed());
    };
    Ok((
        first.parse().map_err(|_| malformed())?,
        second.parse().map_err(|_| malformed())?,
        third.parse().map_err(|_| malformed())?,
    ))
}

impl FromStr for Limit {
    type Err = HeaderError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (max, period, restriction) = parse_triple(value)?;
        Ok(Self {
            max,
            period: Duration::from_secs(period),
            restriction: Duration::from_secs(restriction),
        })
    }
}

impl FromStr for LimitState {
    type Err = HeaderError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (hits, period, active) = parse_triple(value)?;
        Ok(Self {
            hits,
            period: Duration::from_secs(period),
            active_restriction: Duration::from_secs(active),
        })
    }
}

/// Parse `Retry-After` as whole seconds
///
/// GGG and Cloudflare send delta seconds. An HTTP date or garbage yields
/// `None`, and the caller falls back to the policy's own penalty.
#[must_use]
pub fn retry_after<H: Headers + ?Sized>(headers: &H) -> Option<Duration> {
    headers
        .header(RETRY_AFTER_HEADER)
        .and_then(|value| value.trim().parse().ok())
        .map(Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    #[test]
    fn parses_a_two_rule_policy_with_state() {
        let headers = [
            ("x-rate-limit-policy", "trade-search-request-limit"),
            ("X-Rate-Limit-Rules", "Ip,Account"),
            ("X-Rate-Limit-Ip", "8:10:60, 15:60:120,60:300:1800"),
            ("X-Rate-Limit-Ip-State", "1:10:0,1:60:0,1:300:0"),
            ("X-Rate-Limit-Account", "3:5:60"),
            ("X-Rate-Limit-Account-State", "3:5:42"),
        ];
        let parsed = RateLimitHeaders::parse(&headers[..]).unwrap().unwrap();
        assert_eq!(parsed.policy, "trade-search-request-limit");
        assert_eq!(parsed.rules.len(), 2);
        assert_eq!(
            parsed.rules[0].limits[1],
            Limit {
                max: 15,
                period: secs(60),
                restriction: secs(120),
            }
        );
        assert_eq!(parsed.rules[1].name, "Account");
        assert_eq!(
            parsed.rules[1].states,
            vec![LimitState {
                hits: 3,
                period: secs(5),
                active_restriction: secs(42),
            }]
        );
        assert_eq!(parsed.longest_active_restriction(), secs(42));
    }

    #[test]
    fn responses_without_a_policy_parse_to_none() {
        let headers = [("cf-mitigated", "challenge")];
        assert_eq!(RateLimitHeaders::parse(&headers[..]), Ok(None));
    }

    #[test]
    fn a_rule_without_state_has_no_hits() {
        let headers = vec![
            ("X-Rate-Limit-Policy", "p"),
            ("X-Rate-Limit-Rules", "Ip"),
            ("X-Rate-Limit-Ip", "5:10:60"),
        ];
        let parsed = RateLimitHeaders::parse(&headers).unwrap().unwrap();
        assert_eq!(parsed.rules[0].states, Vec::new());
        assert_eq!(parsed.longest_active_restriction(), Duration::ZERO);
    }

    #[test]
    fn missing_rule_headers_are_errors() {
        let no_rules = [("X-Rate-Limit-Policy", "p")];
        assert_eq!(
            RateLimitHeaders::parse(&no_rules[..]),
            Err(HeaderError::Missing(RULES_HEADER.to_owned()))
        );
        let no_limits = [("X-Rate-Limit-Policy", "p"), ("X-Rate-Limit-Rules", "Ip")];
        assert_eq!(
            RateLimitHeaders::parse(&no_limits[..]),
            Err(HeaderError::Missing("X-Rate-Limit-Ip".to_owned()))
        );
        let empty = [("X-Rate-Limit-Policy", " ")];
        assert_eq!(
            RateLimitHeaders::parse(&empty[..]),
            Err(HeaderError::EmptyPolicy)
        );
    }

    #[test]
    fn empty_rule_and_limit_lists_are_errors() {
        let no_rules = [("X-Rate-Limit-Policy", "p"), ("X-Rate-Limit-Rules", " , ")];
        assert_eq!(
            RateLimitHeaders::parse(&no_rules[..]),
            Err(HeaderError::Empty(RULES_HEADER.to_owned()))
        );
        let no_limits = [
            ("X-Rate-Limit-Policy", "p"),
            ("X-Rate-Limit-Rules", "Ip"),
            ("X-Rate-Limit-Ip", ""),
        ];
        assert_eq!(
            RateLimitHeaders::parse(&no_limits[..]),
            Err(HeaderError::Empty("X-Rate-Limit-Ip".to_owned()))
        );
    }

    #[test]
    fn malformed_triples_are_rejected() {
        for bad in ["5:10", "5:10:60:1", "a:10:60", "5:-1:60", "", "5::60"] {
            assert_eq!(
                bad.parse::<Limit>(),
                Err(HeaderError::MalformedTriple(bad.to_owned())),
                "{bad:?}"
            );
        }
        assert!("4294967296:1:1".parse::<LimitState>().is_err());
    }

    #[test]
    fn retry_after_takes_delta_seconds_only() {
        assert_eq!(retry_after(&[("retry-after", " 42 ")][..]), Some(secs(42)));
        assert_eq!(
            retry_after(&[("Retry-After", "Wed, 21 Oct 2026 07:28:00 GMT")][..]),
            None
        );
        assert_eq!(retry_after(&[("Other", "1")][..]), None);
    }
}
