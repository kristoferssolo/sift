//! Property test: random advertised buckets, traffic mixes, latencies and
//! concurrency never exceed a bucket

use proptest::{collection, prelude::*};
use sift_trade::Endpoint;

use crate::{Bucket, EXCHANGE, FETCH, SEARCH, Server, ServerPolicy, ServerRule, run};

/// One rule: distinct periods, because the server's state names a bucket by
/// its period
fn rule(name: &'static str) -> impl Strategy<Value = ServerRule> {
    collection::btree_map(1_u64..40, (1_u32..8, 1_u64..120), 1..=3).prop_map(move |buckets| {
        ServerRule {
            name: name.to_owned(),
            buckets: buckets
                .into_iter()
                .map(|(period, (max, restriction))| Bucket::new(max, period, restriction))
                .collect(),
        }
    })
}

fn policy(name: &'static str) -> impl Strategy<Value = ServerPolicy> {
    (rule("Ip"), proptest::option::of(rule("Account"))).prop_map(move |(ip, account)| {
        ServerPolicy {
            name: name.to_owned(),
            rules: std::iter::once(ip).chain(account).collect(),
        }
    })
}

fn traffic() -> impl Strategy<Value = Vec<Endpoint>> {
    collection::vec(
        prop_oneof![Just(SEARCH), Just(EXCHANGE), Just(FETCH)],
        1..80,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn no_bucket_is_ever_exceeded(
        shared in policy("shared"),
        other in policy("other"),
        fetch_shares in any::<bool>(),
        requests in traffic(),
        concurrency in 1_usize..6,
        seed in any::<u64>(),
    ) {
        // Search and exchange always share a policy; fetch sometimes joins it
        let fetch_policy = usize::from(!fetch_shares);
        let server = Server::new(
            vec![shared, other],
            vec![(SEARCH, 0), (EXCHANGE, 0), (FETCH, fetch_policy)],
        );
        let total = requests.len();

        let report = run(server, requests, concurrency, seed);

        prop_assert_eq!(report.server.violations, 0);
        prop_assert_eq!(report.completed, total);
        prop_assert_eq!(report.server.served.iter().sum::<usize>(), total);
    }
}
