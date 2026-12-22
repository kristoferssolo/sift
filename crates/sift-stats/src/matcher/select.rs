//! Choosing one trade stat among the variants that share a key

use sift_item::{ModSource, Rarity, Roll};
use thiserror::Error;

use crate::{
    Context,
    group::Group,
    matcher::{
        class::ClassKind,
        index::{Rolled, StatIndex, Trade, Variant},
        key::Slot,
        rolls::{conditions_hold, stat_rolls},
    },
};

/// A line matched to one trade stat
#[derive(Clone, Debug, PartialEq)]
pub struct StatMatch<'i> {
    /// Trade stat id, such as `explicit.stat_3299347043`
    pub trade_id: &'i str,
    /// Trade stat text, such as `+# to maximum Life`
    pub trade_text: &'i str,
    /// One roll per stat value in stat order, signed as the trade text shows
    /// it: `12% reduced` reads as `-12` against `#% increased` and as `12`
    /// against `#% reduced`
    pub rolls: Vec<Roll>,
}

/// Why a line has no trade stat; the matcher never guesses
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum Unmatched<'i> {
    #[error("the stat index belongs to the other game")]
    WrongGame,
    #[error("no stat description renders this line")]
    Unknown,
    #[error("the stat is not searchable on the trade site for this modifier source")]
    NotTradable,
    #[error("several trade stats fit this line")]
    Ambiguous(Vec<&'i str>),
}

/// Keep the variants that pass `keep`, unless none would
fn prefer(variants: &mut Vec<&Variant>, keep: impl Fn(&Variant) -> bool) {
    if variants.iter().any(|v| keep(v)) {
        variants.retain(|v| keep(v));
    }
}

impl StatIndex {
    /// Resolve a line key with its numbers to one trade stat
    pub(super) fn resolve(
        &self,
        key: &str,
        numbers: &[Roll],
        context: &Context<'_>,
    ) -> Result<StatMatch<'_>, Unmatched<'_>> {
        if context.game != self.game() {
            return Err(Unmatched::WrongGame);
        }
        let mut candidates: Vec<&Variant> = self
            .variants(key)
            .iter()
            .filter_map(|row| self.variant(*row))
            .filter(|v| literals_agree(&v.slots, numbers))
            .collect();
        if candidates.is_empty() {
            return Err(Unmatched::Unknown);
        }
        let group = Group::for_source(context.source, context.game)
            .iter()
            .copied()
            .find(|group| {
                candidates
                    .iter()
                    .any(|v| self.trades(v, *group).next().is_some())
            })
            .ok_or(Unmatched::NotTradable)?;
        candidates.retain(|v| self.trades(v, group).next().is_some());
        if let Some(stats) = context.name.and_then(|name| self.name_stats(name)) {
            prefer(&mut candidates, |v| {
                self.description(v.description)
                    .is_some_and(|d| d.stats.iter().any(|s| stats.binary_search(s).is_ok()))
            });
        }
        let wanted = rolled_by(context);
        prefer(&mut candidates, |v| {
            self.description(v.description)
                .is_some_and(|d| wanted(d.rolled))
        });
        if let Some(class) = context.class.map(ClassKind::of) {
            let rank = |v: &Variant| {
                self.description(v.description)
                    .map_or(0, |d| class.rank(d.local))
            };
            let best = candidates.iter().map(|v| rank(v)).max().unwrap_or_default();
            candidates.retain(|v| rank(v) == best);
        }
        prefer(&mut candidates, |v| conditions_hold(v, numbers));
        self.choose(&candidates, group, numbers)
    }

    /// Trade stats of a variant in one group; usually one
    fn trades(&self, variant: &Variant, group: Group) -> impl Iterator<Item = Trade> + '_ {
        self.description(variant.description)
            .map_or(&[][..], |d| &d.trades)
            .iter()
            .filter(move |trade| trade.group == group)
            .copied()
    }

    fn choose(
        &self,
        candidates: &[&Variant],
        group: Group,
        numbers: &[Roll],
    ) -> Result<StatMatch<'_>, Unmatched<'_>> {
        let mut trades: Vec<Trade> = candidates
            .iter()
            .flat_map(|v| self.trades(v, group))
            .collect();
        trades.sort_unstable_by_key(|trade| trade.id.0);
        trades.dedup_by_key(|trade| trade.id);
        let (Some(first), [trade]) = (candidates.first(), trades.as_slice()) else {
            return Err(Unmatched::Ambiguous(
                trades.iter().map(|trade| self.text(trade.id)).collect(),
            ));
        };
        let target = trade.variant.and_then(|row| self.variant(row));
        // Signs only carry over within one description
        let shown = target
            .and_then(|t| candidates.iter().find(|v| v.description == t.description))
            .unwrap_or(first);
        let target = target.filter(|t| t.description == shown.description);
        Ok(StatMatch {
            trade_id: self.text(trade.id),
            trade_text: self.text(trade.text),
            rolls: stat_rolls(shown, target, numbers),
        })
    }
}

/// Which modifier kinds can produce a line from this context
///
/// Explicit lines of magic and rare items come from prefixes and suffixes,
/// those of unique items from unique modifiers; any other line needs some
/// modifier that rolls the stat.
fn rolled_by(context: &Context<'_>) -> fn(Rolled) -> bool {
    let explicit = matches!(
        context.source,
        ModSource::Explicit | ModSource::Fractured | ModSource::Desecrated
    );
    match context.rarity {
        Some(Rarity::Magic | Rarity::Rare) if explicit => |r| r.affix,
        Some(Rarity::Unique) if context.source == ModSource::Explicit => |r| r.unique,
        _ => Rolled::any,
    }
}

/// Every literal slot equals the number in the line at its position
fn literals_agree(slots: &[Slot], numbers: &[Roll]) -> bool {
    slots.len() == numbers.len()
        && slots.iter().zip(numbers).all(|(slot, number)| match slot {
            Slot::Literal(value) => (value - number.value).abs() < 1e-9,
            Slot::Stat { .. } => true,
        })
}

#[cfg(test)]
mod tests {
    use sift_data::{Condition, Description, Modifier, Search, Tables, Text, Trade as DataTrade};
    use sift_game::Game;

    use super::*;

    /// Small synthetic bundle; each description is `(template, stats, trades)`
    /// with stats as `(id, min, max, handler)`
    #[derive(Default)]
    struct Synthetic {
        strings: Vec<String>,
        descriptions: Vec<Description>,
        modifiers: Vec<Modifier>,
    }

    type Stat<'a> = (&'a str, Option<i64>, Option<i64>, Option<&'a str>);

    impl Synthetic {
        fn text(&mut self, text: &str) -> Text {
            let id = self
                .strings
                .iter()
                .position(|s| s == text)
                .unwrap_or_else(|| {
                    self.strings.push(text.to_owned());
                    self.strings.len().saturating_sub(1)
                });
            Text(u32::try_from(id).unwrap())
        }

        fn describe(mut self, template: &str, stats: &[Stat<'_>], trades: &[&str]) -> Self {
            let stats = stats
                .iter()
                .map(|(id, min, max, handler)| sift_data::Roll {
                    id: self.text(id),
                    condition: Condition {
                        min: *min,
                        max: *max,
                        negated: false,
                    },
                    format: self.text("#"),
                    handlers: handler.iter().map(|h| self.text(h)).collect(),
                })
                .collect();
            let text = self.text(&template.replace("{0}", "#").replace("{1}", "#"));
            let trades = trades
                .iter()
                .map(|id| DataTrade {
                    id: self.text(id),
                    text,
                })
                .collect();
            let template = self.text(template);
            self.descriptions.push(Description {
                stats,
                template,
                trades,
            });
            self
        }

        /// Give the trades of the last description another text
        fn traded_as(mut self, text: &str) -> Self {
            let text = self.text(text);
            if let Some(last) = self.descriptions.last_mut() {
                last.trades.iter_mut().for_each(|trade| trade.text = text);
            }
            self
        }

        fn modifier(mut self, name: &str, generation_type: &str, stats: &[&str]) -> Self {
            let modifier = Modifier {
                id: self.text(&format!("{name}{generation_type}")),
                name: Some(self.text(name)),
                generation_type: self.text(generation_type),
                level: 1,
                stats: stats.iter().map(|s| self.text(s)).collect(),
            };
            self.modifiers.push(modifier);
            self
        }

        fn index(self, game: Game) -> StatIndex {
            StatIndex::new(
                game,
                Tables {
                    patch: "test".into(),
                    sources: Vec::new(),
                    strings: self.strings,
                    classes: Vec::new(),
                    bases: Vec::new(),
                    descriptions: self.descriptions,
                    modifiers: self.modifiers,
                    search: Search {
                        limit: 0,
                        pools: Vec::new(),
                    },
                },
            )
        }
    }

    fn attack_speed() -> StatIndex {
        Synthetic::default()
            .describe(
                "{0}% increased Attack Speed",
                &[("local_attack_speed_+%", Some(1), None, None)],
                &["explicit.stat_1"],
            )
            .describe(
                "{0}% reduced Attack Speed",
                &[("local_attack_speed_+%", None, Some(-1), Some("negate"))],
                &["explicit.stat_1"],
            )
            .traded_as("#% increased Attack Speed")
            .describe(
                "{0}% increased Attack Speed",
                &[("attack_speed_+%", Some(1), None, None)],
                &["explicit.stat_2", "crafted.stat_2"],
            )
            .index(Game::Poe1)
    }

    fn trade_id<'i>(
        index: &'i StatIndex,
        line: &str,
        context: &Context<'_>,
    ) -> Result<&'i str, Unmatched<'i>> {
        index.match_text(line, context).map(|m| m.trade_id)
    }

    #[test]
    fn item_class_picks_local_or_global() {
        let index = attack_speed();
        let base = Context::new(Game::Poe1);
        let line = "12% increased Attack Speed";
        assert_eq!(
            trade_id(&index, line, &base.with_class("Bows")),
            Ok("explicit.stat_1")
        );
        assert_eq!(
            trade_id(&index, line, &base.with_class("Gloves")),
            Ok("explicit.stat_2")
        );
        assert_eq!(
            trade_id(&index, line, &base.with_class("Rings")),
            Ok("explicit.stat_2")
        );
        assert_eq!(
            trade_id(&index, line, &base),
            Err(Unmatched::Ambiguous(vec![
                "explicit.stat_1",
                "explicit.stat_2"
            ]))
        );
    }

    #[test]
    fn source_group_narrows_and_refuses_missing_groups() {
        let index = attack_speed();
        let crafted = Context::new(Game::Poe1).with_source(ModSource::Crafted);
        assert_eq!(
            trade_id(&index, "9% increased Attack Speed", &crafted),
            Ok("crafted.stat_2")
        );
        let fractured = Context::new(Game::Poe1)
            .with_source(ModSource::Fractured)
            .with_class("Bows");
        assert_eq!(
            trade_id(&index, "9% increased Attack Speed", &fractured),
            Ok("explicit.stat_1")
        );
        let enchant = Context::new(Game::Poe1).with_source(ModSource::Enchant);
        assert_eq!(
            trade_id(&index, "9% increased Attack Speed", &enchant),
            Err(Unmatched::NotTradable)
        );
    }

    #[test]
    fn reduced_wording_negates_the_roll() {
        let index = attack_speed();
        let context = Context::new(Game::Poe1).with_class("Bows");
        let stat = index
            .match_line("10(8-12)% reduced Attack Speed", &context)
            .unwrap();
        assert_eq!(stat.trade_id, "explicit.stat_1");
        assert_eq!(
            stat.rolls,
            [Roll {
                value: -10.0,
                min: Some(-12.0),
                max: Some(-8.0)
            }]
        );
    }

    #[test]
    fn rolls_follow_the_trade_text_sign() {
        let index = Synthetic::default()
            .describe(
                "{0}% reduced Flask Charges used",
                &[("flask_charges_used_+%", None, Some(-1), Some("negate"))],
                &["explicit.stat_6"],
            )
            .describe(
                "{0}% increased Flask Charges used",
                &[("flask_charges_used_+%", Some(1), None, None)],
                &["explicit.stat_6"],
            )
            .traded_as("#% reduced Flask Charges used")
            .index(Game::Poe2);
        let context = Context::new(Game::Poe2);
        let rolls = |line| index.match_line(line, &context).unwrap().rolls;
        assert_eq!(
            rolls("22(20-25)% reduced Flask Charges used"),
            [Roll {
                value: 22.0,
                min: Some(20.0),
                max: Some(25.0)
            }]
        );
        assert_eq!(
            rolls("5% increased Flask Charges used"),
            [Roll {
                value: -5.0,
                min: None,
                max: None
            }]
        );
    }

    #[test]
    fn literal_numbers_must_match() {
        let index = Synthetic::default()
            .describe(
                "Adds 1 to Maximum Life per {0} Intelligence",
                &[("life_per_int", None, None, None)],
                &["explicit.stat_3"],
            )
            .index(Game::Poe2);
        let context = Context::new(Game::Poe2);
        let stat = index
            .match_line("Adds 1 to Maximum Life per 10 Intelligence", &context)
            .unwrap();
        assert_eq!(
            stat.rolls.iter().map(|r| r.value).collect::<Vec<_>>(),
            [10.0]
        );
        assert_eq!(
            index.match_line("Adds 2 to Maximum Life per 10 Intelligence", &context),
            Err(Unmatched::Unknown)
        );
    }

    #[test]
    fn affix_name_and_rarity_choose_the_rolled_stat() {
        let index = Synthetic::default()
            .describe(
                "{0} to Spirit",
                &[("base_spirit", None, None, None)],
                &["explicit.stat_4"],
            )
            .describe(
                "{0} to Spirit",
                &[("spirit_from_equipment", None, None, None)],
                &["explicit.stat_5"],
            )
            .modifier("of Unity", "unique", &["base_spirit"])
            .modifier("Shining", "prefix", &["spirit_from_equipment"])
            .index(Game::Poe2);
        let base = Context::new(Game::Poe2).with_class("Amulets");
        let line = "+30 to Spirit";
        assert!(matches!(
            trade_id(&index, line, &base),
            Err(Unmatched::Ambiguous(_))
        ));
        assert_eq!(
            trade_id(&index, line, &base.with_name("of Unity")),
            Ok("explicit.stat_4")
        );
        let rare = Rarity::Rare;
        assert_eq!(
            trade_id(&index, line, &base.with_rarity(&rare)),
            Ok("explicit.stat_5")
        );
        let unique = Rarity::Unique;
        assert_eq!(
            trade_id(&index, line, &base.with_rarity(&unique)),
            Ok("explicit.stat_4")
        );
    }

    #[test]
    fn multi_line_templates_match_joined_text() {
        let index = Synthetic::default()
            .describe(
                "Gain {0} Rage on Hit\nLose all Rage after {1} seconds",
                &[
                    ("rage_on_hit", None, None, None),
                    ("rage_loss", None, None, None),
                ],
                &["explicit.stat_6"],
            )
            .index(Game::Poe1);
        let stat = index
            .match_text(
                "Gain 3 Rage on Hit\nLose all Rage after 4 seconds",
                &Context::new(Game::Poe1),
            )
            .unwrap();
        assert_eq!(stat.trade_id, "explicit.stat_6");
        assert_eq!(stat.rolls.len(), 2);
    }
}
