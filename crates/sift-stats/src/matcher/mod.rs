//! Stat index, line keys and candidate selection

mod class;
mod index;
mod item;
mod key;
mod rolls;
mod select;
mod text;
mod trade_ids;

pub use crate::matcher::{
    index::StatIndex,
    item::ItemStat,
    select::{StatMatch, Unmatched},
};
