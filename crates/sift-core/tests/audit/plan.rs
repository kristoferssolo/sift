//! What the audit suggests

use sift_core::audit::{Direction, Hides, unit};

use super::*;

/// The list for `text` and `book`
async fn list_of(text: &str, book: PriceBook) -> Arc<Audit> {
    let mut bench = Bench::start(book.game(), text, Some(book));
    bench.show(true);
    bench.audit().await
}

#[test]
fn both_games_get_raises_first_and_lowers_that_say_what_they_hide() {
    run(async {
        let (_bench, poe1) = Bench::ready(Game::Poe1).await;
        let orbs = category(&poe1, "currency->orbs");
        assert_eq!(
            moves(orbs),
            [
                // Only as a single drop; ten of them have their own rule
                "Chromatic Orb T3>T2",
                "Orb of Binding T4>T2",
                "Vaal Orb T3>T2",
                "Orb of Annulment T1>T2",
                "Blessed Orb T1>T2",
                "Orb of Fusing T3>T4",
                "Orb of Scouring T3>T4",
            ]
        );
        let raises = |change: &&Change| change.direction == Direction::Raise;
        assert_eq!(orbs.changes.iter().filter(raises).count(), 3);
        let hides: Vec<_> = orbs.changes.iter().map(|change| change.hides).collect();
        assert_eq!(hides[..5], [Hides::Nothing; 5]);
        assert_eq!(hides[5..], [Hides::SingleDrops, Hides::Everything]);
        let cards = category(&poe1, "divination");
        assert_eq!(moves(cards), ["The Patient T2>T1", "The Hoarder T1>T2"]);
        assert_eq!(moves(category(&poe1, "fragments")), [""; 0]);

        let (_bench, poe2) = Bench::ready(Game::Poe2).await;
        assert_eq!(
            moves(category(&poe2, "currency")),
            [
                "Gemcutter's Prism B>A",
                "Blacksmith's Whetstone C>B",
                "Artificer's Orb A>B",
                "Regal Orb B>C",
            ]
        );
        assert_eq!(moves(category(&poe2, "currency->essences")), [""; 0]);
        assert_eq!(
            moves(category(&poe2, "sockets->runes")),
            ["Body Rune T2>T1"]
        );
    });
}

#[test]
fn prices_and_limits_are_in_the_currency_of_the_game() {
    assert_eq!(unit(Game::Poe1), "Chaos Orb");
    assert_eq!(unit(Game::Poe2), "Exalted Orb");
    run(async {
        // The PoE2 feed counts in divines, 300 exalted each
        let (_bench, audit) = Bench::ready(Game::Poe2).await;
        let currency = category(&audit, "currency");
        let prism = &currency.changes[0];
        assert!((prism.price - 48.0).abs() < 0.01, "{prism:?}");
        let names: Vec<_> = currency.tiers.iter().map(|tier| &tier.name).collect();
        assert_eq!(names, ["S", "A", "B", "C"]);
        let floors: Vec<_> = currency.tiers.iter().map_while(|tier| tier.from).collect();
        assert_eq!(floors.len(), 3, "the last tier has no floor");
        assert!(floors.is_sorted_by(|a, b| a > b), "{floors:?}");
    });
}

#[test]
fn a_price_without_good_evidence_suggests_nothing() {
    run(async {
        for game in GAMES {
            let (_bench, audit) = Bench::ready(game).await;
            let suggested = |base: &str| {
                let mut changes = audit.categories.iter().flat_map(|c| &c.changes);
                changes.any(|change| change.base == base)
            };
            let bad: &[&str] = match game {
                // Today's price only, two days of prices, no price
                Game::Poe1 => &["Orb of Alteration", "The Lover", "Awakened Sextant"],
                // Few traded, today's price only
                Game::Poe2 => &["Armourer's Scrap", "Essence of Electricity"],
            };
            for base in bad {
                assert!(!suggested(base), "{game:?} {base}");
            }
        }
        // The same prices with a week behind them do count
        let week = adjusted(&book(Game::Poe1), |line| line.typical = Some(line.value));
        let audit = list_of(&filter(Game::Poe1), week).await;
        let orbs = moves(category(&audit, "currency->orbs"));
        assert!(
            orbs.contains(&"Orb of Alteration T4>T2".to_owned()),
            "{orbs:?}"
        );
    });
}

#[test]
fn a_new_league_says_that_its_prices_are_too_new() {
    run(async {
        for game in GAMES {
            let new = adjusted(&book(game), |line| line.typical = None);
            let audit = list_of(&filter(game), new).await;
            assert_ne!(audit.categories, []);
            for category in &audit.categories {
                assert!(
                    category.too_new && category.changes.is_empty(),
                    "{category:?}"
                );
            }
            let (_bench, audit) = Bench::ready(game).await;
            assert!(audit.categories.iter().all(|category| !category.too_new));
        }
    });
}

/// Two tiers with an Orb of Regret in the wrong one, below `rule`
fn tiers_below(rule: &str) -> String {
    format!(
        r#"{rule}
Show # $type->orbs $tier->t1
	BaseType == "Divine Orb" "Mirror of Kalandra"
Show # $type->orbs $tier->t2
	BaseType == "Orb of Regret" "Vaal Orb" "Orb of Alchemy"
"#
    )
}

#[test]
fn an_item_moves_only_when_its_name_and_stack_decide() {
    let regret = r#"BaseType == "Orb of Regret""#;
    let moves_below = |rule: String| async move {
        let costly = adjusted(&book(Game::Poe1), |line| {
            if line.name == "Orb of Regret" {
                (line.value, line.typical) = (500.0, Some(500.0));
            }
        });
        let audit = list_of(&tiers_below(&rule), costly).await;
        moves(category(&audit, "orbs"))
    };
    run(async move {
        let suggested = ["Orb of Regret T2>T1"];
        for rule in [
            String::new(),
            // Bigger stacks stay with their rule
            format!("Show\n\tStackSize >= 5\n\t{regret}"),
            // Decorates without deciding
            format!("Show\n\t{regret}\n\tContinue"),
            // Never true of currency
            "Show\n\tSockets >= 5".to_owned(),
        ] {
            assert_eq!(moves_below(rule.clone()).await, suggested, "{rule}");
        }
        for rule in [
            format!("Show\n\tAreaLevel >= 80\n\t{regret}"),
            format!("Show\n\tItemLevel >= 80\n\t{regret}"),
            // May change the look, which the matcher calls undecided too
            format!("Show\n\tAreaLevel >= 80\n\t{regret}\n\tContinue"),
            format!("Show\n\tStackSize >= 5\n\tAreaLevel >= 80\n\t{regret}"),
            // Single drops are not the tier's
            format!("Show\n\tStackSize <= 5\n\t{regret}"),
            format!("Show\n\t{regret}"),
        ] {
            assert_eq!(moves_below(rule.clone()).await, [""; 0], "{rule}");
        }
    });
}

#[test]
fn a_tier_that_would_not_decide_is_no_target() {
    let tiers = |condition: &str| {
        format!(
            r#"Show # $type->orbs $tier->t1
	{condition}
	BaseType == "Divine Orb" "Mirror of Kalandra"
Show # $type->orbs $tier->t2
	BaseType == "Chromatic Orb" "Vaal Orb" "Orb of Alchemy"
"#
        )
    };
    run(async {
        let prices = adjusted(&book(Game::Poe1), |line| {
            if line.name == "Chromatic Orb" {
                (line.value, line.typical) = (500.0, Some(500.0));
            }
        });
        let audit = list_of(&tiers("SetFontSize 40"), prices.clone()).await;
        assert_eq!(moves(category(&audit, "orbs")), ["Chromatic Orb T2>T1"]);
        // The first tier is for stacks only, so single drops of its own
        // items are not in it either
        let audit = list_of(&tiers("StackSize >= 2"), prices).await;
        let all: Vec<_> = audit.categories.iter().flat_map(moves).collect();
        assert_eq!(all, [""; 0]);
    });
}

#[test]
fn a_target_for_some_stacks_only_is_no_target_for_the_others() {
    let tiers = |condition: &str| {
        format!(
            r#"Show # $type->orbs $tier->t1
	BaseType == "Divine Orb" "Mirror of Kalandra" "Vaal Orb"
Show # $type->orbs $tier->t2
	{condition}
	BaseType == "Orb of Regret" "Orb of Alchemy"
Hide
"#
        )
    };
    run(async {
        let prices = adjusted(&book(Game::Poe1), |line| {
            if line.name == "Vaal Orb" {
                (line.value, line.typical) = (0.01, Some(0.01));
            }
        });
        for (condition, expected) in [
            ("StackSize >= 1", &["Vaal Orb T1>T2"][..]),
            // Bigger stacks would fall through to the last rule
            ("StackSize <= 5", &[]),
            ("StackSize == 1", &[]),
        ] {
            let audit = list_of(&tiers(condition), prices.clone()).await;
            let all: Vec<_> = audit.categories.iter().flat_map(moves).collect();
            assert_eq!(all, expected, "{condition}");
        }
    });
}

#[test]
fn only_a_hide_rule_hides() {
    run(async {
        let prices = adjusted(&book(Game::Poe1), |line| {
            if line.name == "Vaal Orb" {
                (line.value, line.typical) = (0.01, Some(0.01));
            }
        });
        for (high, low, hides) in [
            ("Show", "Show", Hides::Nothing),
            ("Show", "Hide", Hides::Everything),
            // Ruthless filters keep a small label instead
            ("Show", "Minimal", Hides::Nothing),
            ("Minimal", "Hide", Hides::Everything),
            ("Hide", "Hide", Hides::Nothing),
        ] {
            let text = format!(
                r#"{high} # $type->orbs $tier->t1
	BaseType == "Divine Orb" "Mirror of Kalandra" "Vaal Orb"
{low} # $type->orbs $tier->t2
	BaseType == "Orb of Regret" "Orb of Alchemy"
"#
            );
            let audit = list_of(&text, prices.clone()).await;
            let orbs = category(&audit, "orbs");
            assert_eq!(moves(orbs), ["Vaal Orb T1>T2"]);
            assert_eq!(orbs.changes[0].hides, hides, "{high} to {low}");
        }
    });
}

#[test]
fn only_ranked_exact_lists_with_prices_are_offered() {
    let rule = |kind: &str, tier: &str, bases: &str| {
        format!("Show # $type->{kind} $tier->{tier}\n\tBaseType {bases}\n")
    };
    let high = r#"== "Divine Orb" "Mirror of Kalandra""#;
    let low = r#"== "Vaal Orb" "Orb of Alchemy""#;
    let text = [
        rule("ranked", "t1", high),
        rule("ranked", "t2", low),
        rule("words", "best", high),
        rule("words", "rest", low),
        rule("single", "t1", high),
        rule("loose", "t1", r#""Divine""#),
        rule("loose", "t2", r#""Vaal""#),
        rule("unpriced", "t1", r#"== "Albino Rhoa Feather""#),
        rule("unpriced", "t2", r#"== "Scroll of Wisdom""#),
        rule("gear", "t1", r#"== "Gold Ring""#),
        rule("gear", "t2", r#"== "Iron Ring""#),
    ];
    run(async {
        for text in [text.concat(), text.concat().replace('\n', "\r\n")] {
            let audit = list_of(&text, book(Game::Poe1)).await;
            let kinds: Vec<_> = audit.categories.iter().map(|c| c.kind.as_str()).collect();
            assert_eq!(kinds, ["ranked"]);
        }
    });
}
