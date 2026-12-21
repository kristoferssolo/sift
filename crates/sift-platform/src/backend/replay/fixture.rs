//! The text format of recorded platform event sequences
//!
//! One event per line: a millisecond offset, a command and its arguments.
//! `#` starts a comment. Offsets never decrease. Rectangles are
//! `x,y+WIDTHxHEIGHT`. A clipboard change names its owner (`game`, `sift`
//! or `other`) after the sequence, or nothing when the owner is unknown.
//!
//! ```text
//! 0    outputs 1@0,0+1920x1080=0,0+1920x1080
//! 0    attach 1 exact 1 0,0+1920x1080 fullscreen Path of Exile
//! 0    focus 1 on
//! 40   overlay-focus on
//! 900  move 1 exact - 10,10+800x600
//! 950  move 1 output 2
//! 960  move 1 unknown
//! 1000 fullscreen 1 off
//! 1100 minimize 1 on
//! 1200 hotkey 3 17
//! 1300 clipboard 42
//! 1350 clipboard 43 game
//! 1400 clipboard -
//! 1500 detach 1
//! ```
//!
//! The same grammar renders the core-facing stream, so expected output is
//! kept as text next to each fixture.
use std::{fmt::Write, str::SplitWhitespace, time::Duration};

use sift_platform_api::{
    ClipboardOwner, ClipboardSequence, GameWindowId, HotkeyId, HotkeyPress, KeyPress, LogicalRect,
    Output, OutputId, PhysicalRect, Placement, PlatformEvent, WindowEvent,
};
use thiserror::Error;

/// A parsed event sequence
#[derive(Debug, PartialEq, Eq)]
pub struct Fixture {
    pub steps: Vec<Step>,
}

/// One event at its offset from the start of the recording
#[derive(Debug, PartialEq, Eq)]
pub struct Step {
    pub at: Duration,
    pub event: PlatformEvent,
}

/// A malformed fixture line
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("fixture line {line}: {problem}")]
pub struct FixtureError {
    pub line: usize,
    pub problem: Problem,
}

/// What is wrong with a fixture line
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Problem {
    #[error("missing {0}")]
    Missing(&'static str),
    #[error("invalid {field}: {value:?}")]
    Invalid { field: &'static str, value: String },
    #[error("unknown command {0:?}")]
    UnknownCommand(String),
    #[error("unexpected trailing {0:?}")]
    Trailing(String),
    #[error("the offset goes back in time")]
    OutOfOrder,
}

impl Fixture {
    /// Parses a fixture
    ///
    /// # Errors
    ///
    /// Returns the first malformed line.
    pub fn parse(text: &str) -> Result<Self, FixtureError> {
        let mut steps: Vec<Step> = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let content = raw.split_once('#').map_or(raw, |(before, _)| before);
            if content.trim().is_empty() {
                continue;
            }
            let line = index.saturating_add(1);
            let step = parse_step(content).map_err(|problem| FixtureError { line, problem })?;
            if steps.last().is_some_and(|last| last.at > step.at) {
                return Err(FixtureError {
                    line,
                    problem: Problem::OutOfOrder,
                });
            }
            steps.push(step);
        }
        Ok(Self { steps })
    }
}

/// Renders an event as one fixture line, without the offset
#[must_use]
pub fn render(event: &PlatformEvent) -> String {
    match event {
        PlatformEvent::Window(event) => render_window(event),
        PlatformEvent::Outputs(outputs) => {
            outputs.iter().fold(String::from("outputs"), |mut line, o| {
                let _ = write!(
                    line,
                    " {}@{}={}",
                    o.id.0,
                    logical(o.logical),
                    physical(o.physical)
                );
                line
            })
        }
        PlatformEvent::OverlayFocus { focused } => format!("overlay-focus {}", on(*focused)),
        PlatformEvent::Hotkey(press) => {
            format!("hotkey {} {}", press.hotkey.0, press.press.sequence())
        }
        PlatformEvent::ClipboardChanged { sequence, owner } => {
            let sequence = sequence.map_or_else(|| "-".into(), |sequence| sequence.0.to_string());
            owner_word(*owner).map_or_else(
                || format!("clipboard {sequence}"),
                |owner| format!("clipboard {sequence} {owner}"),
            )
        }
    }
}

fn render_window(event: &WindowEvent) -> String {
    match event {
        WindowEvent::Attached {
            window,
            title,
            placement,
            fullscreen,
        } => {
            let mode = match fullscreen {
                Some(true) => "fullscreen",
                Some(false) => "windowed",
                None => "unknown",
            };
            format!(
                "attach {} {} {mode} {title}",
                window.0,
                render_placement(placement)
            )
        }
        WindowEvent::Moved { window, placement } => {
            format!("move {} {}", window.0, render_placement(placement))
        }
        WindowEvent::Focus { window, focused } => format!("focus {} {}", window.0, on(*focused)),
        WindowEvent::Minimized { window, minimized } => {
            format!("minimize {} {}", window.0, on(*minimized))
        }
        WindowEvent::Fullscreen { window, fullscreen } => {
            format!("fullscreen {} {}", window.0, on(*fullscreen))
        }
        WindowEvent::Detached { window } => format!("detach {}", window.0),
    }
}

fn render_placement(placement: &Placement) -> String {
    match placement {
        Placement::Exact { rect, output } => {
            let output = output.map_or_else(|| "-".into(), |id| id.0.to_string());
            format!("exact {output} {}", logical(*rect))
        }
        Placement::OutputOnly(id) => format!("output {}", id.0),
        Placement::Unknown => "unknown".into(),
    }
}

fn logical(r: LogicalRect) -> String {
    format!("{},{}+{}x{}", r.x, r.y, r.width, r.height)
}

fn physical(r: PhysicalRect) -> String {
    format!("{},{}+{}x{}", r.x, r.y, r.width, r.height)
}

const fn owner_word(owner: ClipboardOwner) -> Option<&'static str> {
    match owner {
        ClipboardOwner::Game => Some("game"),
        ClipboardOwner::Sift => Some("sift"),
        ClipboardOwner::Other => Some("other"),
        ClipboardOwner::Unknown => None,
    }
}

const fn on(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

fn parse_step(line: &str) -> Result<Step, Problem> {
    let mut tokens = line.split_whitespace();
    let at = Duration::from_millis(number(&mut tokens, "offset")?);
    let command = tokens.next().ok_or(Problem::Missing("command"))?;
    let event = match command {
        "outputs" => PlatformEvent::Outputs(tokens.by_ref().map(output).collect::<Result<_, _>>()?),
        "overlay-focus" => PlatformEvent::OverlayFocus {
            focused: switch(&mut tokens)?,
        },
        "hotkey" => PlatformEvent::Hotkey(HotkeyPress {
            hotkey: HotkeyId(number(&mut tokens, "hotkey")?),
            press: KeyPress::new(number(&mut tokens, "press sequence")?),
        }),
        "clipboard" => PlatformEvent::ClipboardChanged {
            sequence: match tokens
                .next()
                .ok_or(Problem::Missing("clipboard sequence"))?
            {
                "-" => None,
                value => Some(ClipboardSequence(parse(value, "clipboard sequence")?)),
            },
            owner: match tokens.next() {
                None => ClipboardOwner::Unknown,
                Some("game") => ClipboardOwner::Game,
                Some("sift") => ClipboardOwner::Sift,
                Some("other") => ClipboardOwner::Other,
                Some(value) => return Err(invalid("clipboard owner", value)),
            },
        },
        window => PlatformEvent::Window(parse_window(window, &mut tokens)?),
    };
    tokens.next().map_or(Ok(Step { at, event }), |extra| {
        Err(Problem::Trailing(extra.into()))
    })
}

fn parse_window(command: &str, tokens: &mut SplitWhitespace<'_>) -> Result<WindowEvent, Problem> {
    let window = GameWindowId(number(tokens, "window")?);
    Ok(match command {
        "attach" => {
            let placement = parse_placement(tokens)?;
            let fullscreen = match tokens.next().ok_or(Problem::Missing("display mode"))? {
                "fullscreen" => Some(true),
                "windowed" => Some(false),
                "unknown" => None,
                value => return Err(invalid("display mode", value)),
            };
            let title = tokens.by_ref().collect::<Vec<_>>().join(" ");
            if title.is_empty() {
                return Err(Problem::Missing("title"));
            }
            WindowEvent::Attached {
                window,
                title,
                placement,
                fullscreen,
            }
        }
        "move" => WindowEvent::Moved {
            window,
            placement: parse_placement(tokens)?,
        },
        "focus" => WindowEvent::Focus {
            window,
            focused: switch(tokens)?,
        },
        "minimize" => WindowEvent::Minimized {
            window,
            minimized: switch(tokens)?,
        },
        "fullscreen" => WindowEvent::Fullscreen {
            window,
            fullscreen: switch(tokens)?,
        },
        "detach" => WindowEvent::Detached { window },
        other => return Err(Problem::UnknownCommand(other.into())),
    })
}

fn parse_placement(tokens: &mut SplitWhitespace<'_>) -> Result<Placement, Problem> {
    match tokens.next().ok_or(Problem::Missing("placement"))? {
        "exact" => {
            let output = match tokens.next().ok_or(Problem::Missing("output"))? {
                "-" => None,
                value => Some(OutputId(parse(value, "output")?)),
            };
            let (x, y, width, height) = rect(tokens.next().ok_or(Problem::Missing("rect"))?)?;
            Ok(Placement::Exact {
                rect: LogicalRect {
                    x,
                    y,
                    width,
                    height,
                },
                output,
            })
        }
        "output" => Ok(Placement::OutputOnly(OutputId(number(tokens, "output")?))),
        "unknown" => Ok(Placement::Unknown),
        value => Err(invalid("placement", value)),
    }
}

/// `ID@LOGICAL=PHYSICAL`
fn output(token: &str) -> Result<Output, Problem> {
    let (id, rects) = token
        .split_once('@')
        .ok_or_else(|| invalid("output", token))?;
    let (logical, physical) = rects
        .split_once('=')
        .ok_or_else(|| invalid("output", token))?;
    let (x, y, width, height) = rect(logical)?;
    let (px, py, pwidth, pheight) = rect(physical)?;
    Ok(Output {
        id: OutputId(parse(id, "output id")?),
        logical: LogicalRect {
            x,
            y,
            width,
            height,
        },
        physical: PhysicalRect {
            x: px,
            y: py,
            width: pwidth,
            height: pheight,
        },
    })
}

/// `X,Y+WIDTHxHEIGHT`
fn rect(token: &str) -> Result<(i32, i32, u32, u32), Problem> {
    let malformed = || invalid("rect", token);
    let (origin, size) = token.split_once('+').ok_or_else(malformed)?;
    let (x, y) = origin.split_once(',').ok_or_else(malformed)?;
    let (width, height) = size.split_once('x').ok_or_else(malformed)?;
    Ok((
        parse(x, "rect")?,
        parse(y, "rect")?,
        parse(width, "rect")?,
        parse(height, "rect")?,
    ))
}

fn switch(tokens: &mut SplitWhitespace<'_>) -> Result<bool, Problem> {
    match tokens.next().ok_or(Problem::Missing("on or off"))? {
        "on" => Ok(true),
        "off" => Ok(false),
        value => Err(invalid("on or off", value)),
    }
}

fn number<T: std::str::FromStr>(
    tokens: &mut SplitWhitespace<'_>,
    field: &'static str,
) -> Result<T, Problem> {
    parse(tokens.next().ok_or(Problem::Missing(field))?, field)
}

fn parse<T: std::str::FromStr>(value: &str, field: &'static str) -> Result<T, Problem> {
    value.parse().map_err(|_| invalid(field, value))
}

fn invalid(field: &'static str, value: &str) -> Problem {
    Problem::Invalid {
        field,
        value: value.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "\
0    outputs 1@0,0+1920x1080=0,0+1920x1080 2@1920,0+2560x1440=1920,0+3840x2160
0    attach 1 exact 1 0,0+1920x1080 fullscreen Path of Exile 2
0    focus 1 on
40   overlay-focus on
900  move 1 exact - -10,10+800x600
950  move 1 output 2
960  move 1 unknown
1000 fullscreen 1 off
1100 minimize 1 on
1200 hotkey 3 17
1300 clipboard 42
1350 clipboard 43 game
1400 clipboard -
1450 clipboard - sift
1500 detach 1
";

    #[test]
    fn rendering_a_parsed_fixture_reproduces_it() {
        let fixture = Fixture::parse(EXAMPLE).unwrap();
        let rendered = fixture.steps.iter().fold(String::new(), |mut text, step| {
            let _ = writeln!(text, "{:<4} {}", step.at.as_millis(), render(&step.event));
            text
        });
        assert_eq!(rendered, EXAMPLE);
    }

    #[test]
    fn comments_and_blank_lines_are_skipped() {
        let fixture = Fixture::parse("# header\n\n10 detach 4 # closed\n").unwrap();
        assert_eq!(fixture.steps.len(), 1);
    }

    #[test]
    fn malformed_lines_name_the_line_and_the_problem() {
        let cases = [
            ("0 wobble 1", Problem::UnknownCommand("wobble".into())),
            ("0 focus 1", Problem::Missing("on or off")),
            ("0 focus 1 maybe", invalid("on or off", "maybe")),
            ("0 detach 1 now", Problem::Trailing("now".into())),
            ("0 attach 1 unknown windowed", Problem::Missing("title")),
            ("0 move 1 exact 1 0,0+10", invalid("rect", "0,0+10")),
            ("0 clipboard 4 wine", invalid("clipboard owner", "wine")),
            ("0 clipboard 4 game now", Problem::Trailing("now".into())),
        ];
        for (text, problem) in cases {
            assert_eq!(
                Fixture::parse(&format!("# lead\n{text}")),
                Err(FixtureError { line: 2, problem }),
                "{text}"
            );
        }
        assert_eq!(
            Fixture::parse("5 detach 1\n4 detach 1"),
            Err(FixtureError {
                line: 2,
                problem: Problem::OutOfOrder
            })
        );
    }
}
