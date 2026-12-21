//! Integration tests of the rate limiter against a simulated trade server
//!
//! Shared helpers live at the crate root so child modules can use them
//! without widening their visibility
#![cfg(test)]

mod paths;
mod properties;
mod reservations;
mod simulation;

use std::{
    cell::Cell,
    collections::VecDeque,
    fmt::Write,
    rc::Rc,
    time::{Duration, Instant},
};

use sift_game::Clock;
use sift_trade::{Completion, Denied, Endpoint, Limit, Permit, RateLimiter, WaitReason};

/// A clock the test moves by hand, shared between the test and the limiter
#[derive(Clone, Debug)]
struct ManualClock(Rc<Cell<Instant>>);

impl ManualClock {
    fn new() -> Self {
        Self(Rc::new(Cell::new(Instant::now())))
    }

    fn advance(&self, by: Duration) {
        self.0.set(self.0.get().checked_add(by).unwrap());
    }

    fn set(&self, to: Instant) {
        assert!(to >= self.0.get(), "time never runs backwards");
        self.0.set(to);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        self.0.get()
    }
}

/// Headers as the limiter takes them
type HeaderList = Vec<(String, String)>;

fn headers(pairs: &[(&str, &str)]) -> HeaderList {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

#[derive(Clone, Debug)]
struct ServerPolicy {
    name: String,
    rules: Vec<ServerRule>,
}

#[derive(Clone, Debug)]
struct ServerRule {
    name: String,
    buckets: Vec<Bucket>,
}

#[derive(Clone, Debug)]
struct Bucket {
    limit: Limit,
    log: VecDeque<Instant>,
}

impl Bucket {
    const fn new(max: u32, period_secs: u64, restriction_secs: u64) -> Self {
        Self {
            limit: Limit {
                max,
                period: Duration::from_secs(period_secs),
                restriction: Duration::from_secs(restriction_secs),
            },
            log: VecDeque::new(),
        }
    }

    fn prune(&mut self, at: Instant) {
        while self
            .log
            .front()
            .is_some_and(|hit| at.duration_since(*hit) >= self.limit.period)
        {
            self.log.pop_front();
        }
    }

    fn full(&self) -> bool {
        self.log.len() >= usize::try_from(self.limit.max).unwrap()
    }
}

/// A trade server that enforces advertised buckets and counts violations
///
/// Each bucket counts a hit while less than its period has passed since the
/// hit arrived. A request that would push any bucket of its policy past its
/// maximum is a violation and gets a 429.
#[derive(Debug)]
struct Server {
    policies: Vec<ServerPolicy>,
    routes: Vec<(Endpoint, usize)>,
    violations: usize,
    /// Requests counted per policy index
    served: Vec<usize>,
}

impl Server {
    /// `routes` maps each endpoint to the index of its policy
    fn new(policies: Vec<ServerPolicy>, routes: Vec<(Endpoint, usize)>) -> Self {
        let served = vec![0; policies.len()];
        Self {
            policies,
            routes,
            violations: 0,
            served,
        }
    }

    /// Count a request that arrives at `at` and answer it
    fn handle(&mut self, endpoint: &Endpoint, at: Instant) -> (u16, HeaderList) {
        let index = self
            .routes
            .iter()
            .find(|(route, _)| route == endpoint)
            .map(|(_, index)| *index)
            .expect("every endpoint has a route");
        let policy = &mut self.policies[index];
        let mut exceeded = false;
        for bucket in policy.rules.iter_mut().flat_map(|rule| &mut rule.buckets) {
            bucket.prune(at);
            exceeded |= bucket.full();
        }
        let status = if exceeded {
            self.violations = self.violations.saturating_add(1);
            429
        } else {
            for bucket in policy.rules.iter_mut().flat_map(|rule| &mut rule.buckets) {
                bucket.log.push_back(at);
            }
            self.served[index] = self.served[index].saturating_add(1);
            200
        };
        let mut headers = vec![
            ("X-Rate-Limit-Policy".to_owned(), policy.name.clone()),
            (
                "X-Rate-Limit-Rules".to_owned(),
                policy
                    .rules
                    .iter()
                    .map(|rule| rule.name.as_str())
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        ];
        for rule in &policy.rules {
            let (mut limits, mut counts) = (String::new(), String::new());
            for (position, bucket) in rule.buckets.iter().enumerate() {
                let separator = if position == 0 { "" } else { "," };
                let Limit {
                    max,
                    period,
                    restriction,
                } = bucket.limit;
                let (period, restriction) = (period.as_secs(), restriction.as_secs());
                write!(limits, "{separator}{max}:{period}:{restriction}").unwrap();
                write!(counts, "{separator}{}:{period}:0", bucket.log.len()).unwrap();
            }
            headers.push((format!("X-Rate-Limit-{}", rule.name), limits));
            headers.push((format!("X-Rate-Limit-{}-State", rule.name), counts));
        }
        if exceeded {
            headers.push(("Retry-After".to_owned(), "60".to_owned()));
        }
        (status, headers)
    }
}

const SEARCH: Endpoint = Endpoint::new("search");
const EXCHANGE: Endpoint = Endpoint::new("exchange");
const FETCH: Endpoint = Endpoint::new("fetch");

/// Latency each way, well past the limiter's one-second margin, so the
/// limiter cannot rely on requests arriving soon after they are sent
const MAX_LATENCY_MS: u64 = 5000;

/// A small deterministic generator, so runs replay exactly
#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    const fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    const fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    const fn below(&mut self, bound: u64) -> u64 {
        self.next().checked_rem(bound).unwrap()
    }

    fn latency(&mut self) -> Duration {
        Duration::from_millis(self.below(MAX_LATENCY_MS))
    }
}

struct Flight {
    endpoint: Endpoint,
    permit: Permit,
    arrive_at: Instant,
    respond_at: Instant,
    response: Option<(u16, HeaderList)>,
}

#[derive(Debug)]
struct Report {
    server: Server,
    completed: usize,
    elapsed: Duration,
    limiter: RateLimiter<ManualClock>,
}

/// Send every request in `requests` with at most `concurrency` in flight
fn run(server: Server, requests: Vec<Endpoint>, concurrency: usize, seed: u64) -> Report {
    let clock = ManualClock::new();
    let start = sift_game::Clock::now(&clock);
    let mut limiter = RateLimiter::new(clock.clone());
    let mut server = server;
    let mut rng = Rng::new(seed);
    let mut queue: VecDeque<Endpoint> = requests.into();
    let mut flights: Vec<Flight> = Vec::new();
    let mut completed: usize = 0;

    while !(queue.is_empty() && flights.is_empty()) {
        let now = sift_game::Clock::now(&clock);
        // Arrivals first, in arrival order, then responses, then new sends
        flights.sort_by_key(|flight| flight.arrive_at);
        for flight in flights
            .iter_mut()
            .filter(|flight| flight.response.is_none() && flight.arrive_at <= now)
        {
            flight.response = Some(server.handle(&flight.endpoint, flight.arrive_at));
        }
        let (done, pending): (Vec<_>, Vec<_>) = flights
            .into_iter()
            .partition(|flight| flight.respond_at <= now);
        flights = pending;
        let mut done = done;
        done.sort_by_key(|flight| flight.respond_at);
        for flight in done {
            let (status, headers) = flight.response.expect("arrival precedes response");
            let outcome = limiter.complete(flight.permit, status, &headers);
            assert_eq!(outcome.completion, Completion::Success);
            assert_eq!(outcome.malformed_headers, None);
            completed = completed.saturating_add(1);
        }

        let mut wake: Option<Instant> = None;
        let mut index = 0;
        while index < queue.len() && flights.len() < concurrency {
            match limiter.acquire(&queue[index]) {
                Ok(permit) => {
                    let endpoint = queue.remove(index).expect("index is in range");
                    let arrive_at = now.checked_add(rng.latency()).unwrap();
                    flights.push(Flight {
                        endpoint,
                        permit,
                        arrive_at,
                        respond_at: arrive_at.checked_add(rng.latency()).unwrap(),
                        response: None,
                    });
                }
                Err(Denied::Wait { until, .. }) => {
                    wake = Some(wake.map_or(until, |wake| wake.min(until)));
                    index = index.saturating_add(1);
                }
                Err(Denied::Discovering | Denied::InFlight) => index = index.saturating_add(1),
                Err(Denied::Challenged) => panic!("the simulated server never challenges"),
            }
        }

        let next_event = flights
            .iter()
            .map(|flight| match flight.response {
                None => flight.arrive_at,
                Some(_) => flight.respond_at,
            })
            .chain(wake)
            .min();
        match next_event {
            Some(next) => clock.set(next.max(now)),
            None => assert!(queue.is_empty(), "the limiter stalled with work queued"),
        }
    }

    Report {
        elapsed: sift_game::Clock::now(&clock).duration_since(start),
        server,
        completed,
        limiter,
    }
}

const POLICY: &str = "trade-search-request-limit";

fn policy_headers(state: &str) -> HeaderList {
    headers(&[
        ("X-Rate-Limit-Policy", POLICY),
        ("X-Rate-Limit-Rules", "Ip"),
        ("X-Rate-Limit-Ip", "3:10:60"),
        ("X-Rate-Limit-Ip-State", state),
    ])
}

fn limiter() -> (ManualClock, RateLimiter<ManualClock>) {
    let clock = ManualClock::new();
    (clock.clone(), RateLimiter::new(clock))
}

/// Map `endpoints` to [`POLICY`] with one successful request each
fn learn(limiter: &mut RateLimiter<ManualClock>, endpoints: &[Endpoint]) {
    for (hits, endpoint) in (1..).zip(endpoints) {
        let permit = limiter.acquire(endpoint).unwrap();
        let state = format!("{hits}:10:0");
        let outcome = limiter.complete(permit, 200, &policy_headers(&state));
        assert_eq!(outcome.completion, Completion::Success);
    }
}

fn wait_reason(result: Result<Permit, Denied>) -> WaitReason {
    match result {
        Err(Denied::Wait { reason, .. }) => reason,
        other => panic!("expected a wait, got {other:?}"),
    }
}
