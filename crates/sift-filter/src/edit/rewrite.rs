//! Turns edits into text replacements on the lines they concern

use std::collections::{BTreeMap, HashMap, hash_map::Entry};

use crate::{
    edit::{
        BaseLineError, BaseMove, EditError, LastBase,
        setting::{ActionLine, Setting},
        splice::Step,
        style::is_quotable,
        tier::Tier,
    },
    keyword::{Action, Keyword, Visibility},
    syntax::{Block, BlockId, Document, Line, LineEnding, Rule, Span, Statement, Token, TokenKind},
};

/// `Hide` works only in normal filters and `Minimal` only in Ruthless ones,
/// so a filter that already uses one of them cannot take the other
pub(super) fn visibility(
    step: &mut Step,
    block: Block<'_>,
    to: Visibility,
) -> Result<(), EditError> {
    if block.visibility() == to {
        return Ok(());
    }
    let doc = block.document();
    let others_use = |visibility| {
        doc.blocks()
            .any(|other| other.id() != block.id() && other.visibility() == visibility)
    };
    match to {
        Visibility::Hide if others_use(Visibility::Minimal) => {
            return Err(EditError::HideInRuthless);
        }
        Visibility::Minimal if others_use(Visibility::Hide) => {
            return Err(EditError::MinimalOutsideRuthless);
        }
        _ => {}
    }
    if let Some(keyword) = block.header().tokens().first() {
        step.replace(doc.text(), keyword.span, to.name());
    }
    Ok(())
}

/// Leave exactly the setting's lines for its actions, reusing existing lines
/// from the last one back
pub(super) fn set(step: &mut Step, block: Block<'_>, setting: &Setting) {
    let wanted = setting.lines(may_inherit_custom_sound(block));
    let existing = action_rules(block, setting.replaces());
    let surplus = existing.len().saturating_sub(wanted.len());
    let (surplus, reused) = existing.split_at_checked(surplus).unwrap_or_default();
    for rule in surplus {
        remove_line(step, block.document(), *rule);
    }
    for (rule, line) in reused.iter().zip(&wanted) {
        rewrite_line(step, block.document(), *rule, line);
    }
    let missing = wanted.get(reused.len()..).unwrap_or_default();
    if !missing.is_empty() {
        insert_lines(step, block, missing);
    }
}

/// Whether an earlier `Continue` block or import can give the block's items a
/// custom sound
fn may_inherit_custom_sound(block: Block<'_>) -> bool {
    let custom = [Action::CustomAlertSound, Action::CustomAlertSoundOptional];
    block
        .document()
        .statements()
        .take_while(|statement| !matches!(statement, Statement::Block(b) if b.id() == block.id()))
        .any(|statement| match statement {
            Statement::Block(earlier) => {
                earlier.continues() && !action_rules(earlier, &custom).is_empty()
            }
            Statement::Import(_) => true,
        })
}

pub(super) fn unset(step: &mut Step, block: Block<'_>, actions: &[Action]) {
    for rule in action_rules(block, actions) {
        remove_line(step, block.document(), rule);
    }
}

fn action_rules<'d>(block: Block<'d>, actions: &[Action]) -> Vec<Rule<'d>> {
    block
        .rules()
        .filter(|rule| matches!(rule.keyword(), Keyword::Action(a) if actions.contains(&a)))
        .collect()
}

/// Tokens before the line's comment
fn code_tokens(line: Line<'_>) -> &[Token] {
    let tokens = line.tokens();
    let end = tokens
        .iter()
        .position(|token| token.kind == TokenKind::Comment)
        .unwrap_or(tokens.len());
    tokens.get(..end).unwrap_or_default()
}

/// The keyword, spacing and comment stay as written when the action does
fn rewrite_line(step: &mut Step, doc: &Document, rule: Rule<'_>, line: &ActionLine) {
    let Some((keyword, args)) = code_tokens(rule.line()).split_first() else {
        return;
    };
    let same_action = rule.keyword() == Keyword::Action(line.action);
    let current: Vec<&str> = args
        .iter()
        .map(|token| rule.line().token_text(token))
        .collect();
    if same_action && current.join(" ") == line.args {
        return;
    }
    let ends = args.first().zip(args.last());
    let end = ends.map_or(keyword.span.end, |(_, last)| last.span.end);
    match ends {
        Some((first, _)) if same_action => {
            let start = first.span.start;
            step.replace(doc.text(), Span { start, end }, line.args.as_str());
        }
        _ => {
            let start = keyword.span.start;
            let text = format!("{} {}", line.action.name(), line.args);
            step.replace(doc.text(), Span { start, end }, text);
        }
    }
}

/// Delete a line with its ending, or only its code when it has a comment
fn remove_line(step: &mut Step, doc: &Document, rule: Rule<'_>) {
    let line = rule.line();
    let tokens = line.tokens();
    let comment = tokens.iter().find(|t| t.kind == TokenKind::Comment);
    let span = match (comment, tokens.first()) {
        (Some(comment), Some(keyword)) => Span {
            start: keyword.span.start,
            end: comment.span.start,
        },
        _ => line.full_span(),
    };
    step.replace(doc.text(), span, "");
}

fn indentation(line: Line<'_>) -> &str {
    let text = line.text();
    let content = text.trim_start();
    text.strip_suffix(content).unwrap_or_default()
}

/// Add lines after the block's last line that is not `Continue`, copying the
/// neighbours' indentation and line ending
fn insert_lines(step: &mut Step, block: Block<'_>, lines: &[ActionLine]) {
    let doc = block.document();
    let anchor = block
        .rules()
        .filter(|rule| !rule.is_continue())
        .last()
        .map_or_else(|| block.header(), |rule| rule.line());
    let indent = block
        .rules()
        .next()
        .or_else(|| doc.blocks().find_map(|block| block.rules().next()))
        .map_or("\t", |rule| indentation(rule.line()));
    let new: Vec<String> = lines
        .iter()
        .map(|line| format!("{indent}{} {}", line.action.name(), line.args))
        .collect();
    let text = match anchor.ending() {
        LineEnding::None => {
            // The file's last line has no ending, and neither does its new one
            let ending = match doc.line(1).map(|line| line.ending()) {
                None | Some(LineEnding::None) => LineEnding::Lf,
                Some(ending) => ending,
            };
            format!("{0}{1}", ending.as_str(), new.join(ending.as_str()))
        }
        ending => format!("{1}{0}", ending.as_str(), new.join(ending.as_str())),
    };
    step.insert(anchor.full_span().end, text);
}

/// Take a base type out of a block; `true` when that comments the block out
pub(super) fn remove_base(
    step: &mut Step,
    block: Block<'_>,
    base: &str,
    last: LastBase,
) -> Result<bool, EditError> {
    relist(step, block, &[base], &[], last)
}

/// Append a base type to a block's list, unless it is there
pub(super) fn add_base(step: &mut Step, block: Block<'_>, base: &str) -> Result<(), EditError> {
    relist(step, block, &[], &[base], LastBase::Refuse).map(|_| ())
}

/// Take the names in `out` off a block's list and append those in `new`;
/// `true` when that comments the block out
pub(super) fn relist(
    step: &mut Step,
    block: Block<'_>,
    out: &[&str],
    new: &[&str],
    last: LastBase,
) -> Result<bool, EditError> {
    if let Some(name) = new.iter().find(|name| !is_quotable(name)) {
        return Err(EditError::InvalidName((*name).into()));
    }
    let line = block.base_line()?;
    let names: Vec<&str> = line.args().collect();
    if let Some(name) = out.iter().find(|name| !names.contains(name)) {
        return Err(EditError::NotListed((*name).into()));
    }
    let kept: Vec<bool> = names.iter().map(|name| !out.contains(name)).collect();
    let is_kept = |name: &str| names.iter().zip(&kept).any(|(n, kept)| *kept && *n == name);
    let added: String = new
        .iter()
        .filter(|name| !is_kept(name))
        .flat_map(|name| [" \"", name, "\""])
        .collect();
    let text = block.document().text();
    let tokens = line.arg_tokens();
    let (first_token, last_token) = tokens
        .first()
        .zip(tokens.last())
        .ok_or(BaseLineError::Malformed)?;
    let end = last_token.span.end;
    let Some(first_kept) = kept.iter().position(|kept| *kept) else {
        return match (added.is_empty(), last) {
            (false, _) => {
                let start = first_token.span.start;
                step.replace(text, Span { start, end }, added.trim_start());
                Ok(false)
            }
            (true, LastBase::Refuse) => Err(EditError::LastBase(
                names.first().copied().unwrap_or_default().into(),
            )),
            (true, LastBase::CommentOut) => {
                comment_out(step, block);
                Ok(true)
            }
        };
    };
    for (index, _) in kept.iter().enumerate().filter(|(_, kept)| !**kept) {
        // A name goes with the space that joins it to the kept names
        let span = if index > first_kept {
            tokens
                .get(index.saturating_sub(1))
                .zip(tokens.get(index))
                .map(|(before, name)| Span {
                    start: before.span.end,
                    end: name.span.end,
                })
        } else {
            tokens
                .get(index)
                .zip(tokens.get(index.saturating_add(1)))
                .map(|(name, next)| Span {
                    start: name.span.start,
                    end: next.span.start,
                })
        };
        if let Some(span) = span {
            step.replace(text, span, "");
        }
    }
    if !added.is_empty() {
        step.insert(end, added);
    }
    Ok(false)
}

/// Make every move or none; `true` when that comments a block out
///
/// Each list is rewritten once with everything that leaves and joins it, so
/// a tier that trades all its names for others stays.
pub(super) fn move_bases(
    step: &mut Step,
    doc: &Document,
    moves: &[BaseMove],
    last: LastBase,
) -> Result<bool, EditError> {
    let find = |id| doc.block(id).ok_or(EditError::UnknownBlock);
    let mut siblings: HashMap<BlockId, Vec<BlockId>> = HashMap::new();
    let mut lists: BTreeMap<usize, (Block<'_>, Vec<&str>, Vec<&str>)> = BTreeMap::new();
    for BaseMove { from, to, base } in moves {
        let (from, to) = (find(*from)?, find(*to)?);
        let tiers = match siblings.entry(from.id()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let tiers = from.tiers()?;
                entry.insert(tiers.iter().map(|tier| tier.block.id()).collect())
            }
        };
        if from.id() == to.id() || !tiers.contains(&to.id()) {
            return Err(EditError::NotSibling);
        }
        let (_, out, _) = lists
            .entry(from.span().first)
            .or_insert_with(|| (from, Vec::new(), Vec::new()));
        if out.contains(&base.as_str()) {
            // An earlier move already takes it out of this list
            return Err(EditError::NotListed(base.clone()));
        }
        out.push(base);
        let (_, _, new) = lists
            .entry(to.span().first)
            .or_insert_with(|| (to, Vec::new(), Vec::new()));
        if !new.contains(&base.as_str()) {
            new.push(base);
        }
    }
    let mut commented_out = false;
    for (block, out, new) in lists.into_values() {
        commented_out |= relist(step, block, &out, &new, last)?;
    }
    Ok(commented_out)
}

pub(super) fn move_base(
    step: &mut Step,
    from: Block<'_>,
    to: Block<'_>,
    base: &str,
    last: LastBase,
) -> Result<bool, EditError> {
    let is_target = |tier: &Tier<'_>| tier.block.id() == to.id();
    if !from.tiers()?.iter().any(is_target) {
        return Err(EditError::NotSibling);
    }
    if from.id() == to.id() {
        let listed = from.base_line()?.args().any(|name| name == base);
        return if listed {
            Ok(false)
        } else {
            Err(EditError::NotListed(base.into()))
        };
    }
    let commented_out = remove_base(step, from, base, last)?;
    add_base(step, to, base)?;
    Ok(commented_out)
}

/// Put `#` before every line of a block that has text, as `FilterBlade`
/// writes disabled tiers
fn comment_out(step: &mut Step, block: Block<'_>) {
    for line in block.lines().filter(|line| !line.tokens().is_empty()) {
        step.insert(line.span().start, "#");
    }
}
