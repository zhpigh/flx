//! Argument parser for `flxctl feedback preview|bundle|friction|crash`.

use crate::args::{CliParseError, Commands, FeedbackCommands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

pub(crate) fn parse_feedback_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'feedback' (expected: preview|bundle|friction|crash)",
        ));
    };
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    match sub.as_str() {
        "preview" => {
            let (mut summary, mut kind, mut error_code, mut contact, mut offline) =
                (None, "bug".to_string(), None, None, false);
            let mut repro_steps = Vec::new();
            while let Some(tok) = cur.next_token() {
                if tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    match f {
                        "--summary" => summary = Some(cur.take_val(f, v)?),
                        "--kind" => kind = cur.take_val(f, v)?,
                        "--repro" => repro_steps.push(cur.take_val(f, v)?),
                        "--error-code" => error_code = Some(cur.take_val(f, v)?),
                        "--contact" => contact = Some(cur.take_val(f, v)?),
                        "--offline" => offline = true,
                        _ => return Err(unexpected_flag(tok)),
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            let summary = resolve_summary(summary, &pos, "feedback preview")?;
            Ok(Commands::Feedback {
                action: Box::new(FeedbackCommands::Preview {
                    summary,
                    kind,
                    repro_steps,
                    error_code,
                    contact,
                    offline,
                }),
            })
        }
        "bundle" => {
            let (mut summary, mut kind, mut channel, mut out_dir, mut relay_url) = (
                None,
                "bug".to_string(),
                "local-bundle".to_string(),
                None,
                None,
            );
            let (mut consent, mut offline) = (false, false);
            while let Some(tok) = cur.next_token() {
                if tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    match f {
                        "--summary" => summary = Some(cur.take_val(f, v)?),
                        "--kind" => kind = cur.take_val(f, v)?,
                        "--channel" => channel = cur.take_val(f, v)?,
                        "--out-dir" => out_dir = Some(cur.take_val(f, v)?),
                        "--relay-url" => relay_url = Some(cur.take_val(f, v)?),
                        "--consent" => consent = true,
                        "--offline" => offline = true,
                        _ => return Err(unexpected_flag(tok)),
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            let summary = resolve_summary(summary, &pos, "feedback bundle")?;
            Ok(Commands::Feedback {
                action: Box::new(FeedbackCommands::Bundle {
                    summary,
                    kind,
                    channel,
                    out_dir,
                    relay_url,
                    consent,
                    offline,
                }),
            })
        }
        "friction" => {
            let (mut tool, mut summary, mut category, mut error_code) =
                ("flxctl".to_string(), None, "other".to_string(), None);
            let (mut latency_ms, mut retries, mut list) = (None, 0u32, false);
            while let Some(tok) = cur.next_token() {
                if tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    match f {
                        "--tool" => tool = cur.take_val(f, v)?,
                        "--summary" => summary = Some(cur.take_val(f, v)?),
                        "--category" => category = cur.take_val(f, v)?,
                        "--error-code" => error_code = Some(cur.take_val(f, v)?),
                        "--latency-ms" => latency_ms = Some(cur.take_num(f, v)?),
                        "--retries" => retries = cur.take_num(f, v)?,
                        "--list" => list = true,
                        _ => return Err(unexpected_flag(tok)),
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            if !list && summary.is_none() {
                if !pos.is_empty() {
                    summary = Some(pos.join(" "));
                } else {
                    return Err(CliParseError::err(
                        "error: 'feedback friction' requires --summary <TEXT> or --list",
                    ));
                }
            }
            Ok(Commands::Feedback {
                action: Box::new(FeedbackCommands::Friction {
                    tool,
                    summary: summary.unwrap_or_default(),
                    category,
                    error_code,
                    latency_ms,
                    retries,
                    list,
                }),
            })
        }
        "crash" => {
            let mut dismiss = false;
            while let Some(tok) = cur.next_token() {
                if tok == "--dismiss" {
                    dismiss = true;
                } else {
                    return Err(unexpected_flag(tok));
                }
            }
            Ok(Commands::Feedback {
                action: Box::new(FeedbackCommands::Crash { dismiss }),
            })
        }
        _ => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'feedback {sub}'"
        ))),
    }
}

fn resolve_summary(
    explicit: Option<String>,
    pos: &[String],
    cmd: &str,
) -> Result<String, CliParseError> {
    match explicit {
        Some(s) => {
            no_extra_pos(pos)?;
            Ok(s)
        }
        None if !pos.is_empty() => Ok(pos.join(" ")),
        None => Err(CliParseError::err(format!(
            "error: missing required --summary <TEXT> for '{cmd}'"
        ))),
    }
}
