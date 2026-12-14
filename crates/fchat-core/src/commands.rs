use fchat_protocol::{ChannelMode, ClientCommand, Status};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandContext {
    Console,
    Channel,
    Private,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPermission {
    Everyone,
    RoomOp,
    RoomOwner,
    ChannelMod,
    ChatOp,
    Admin,
}

#[derive(Debug, Clone)]
pub struct CommandHelpEntry {
    pub name: &'static str,
    pub syntax: &'static str,
    pub description: &'static str,
    pub permission: CommandPermission,
}

pub const COMMAND_HELP: &[CommandHelpEntry] = &[
    CommandHelpEntry { name: "/me", syntax: "/me <action>", description: "Send an emote/action message", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/join", syntax: "/join <channel>", description: "Join a public or private channel by name/ID", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/close", syntax: "/close", description: "Close the current PM or leave the current channel", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/priv", syntax: "/priv <character>", description: "Open a private message conversation", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/status", syntax: "/status <online|looking|away|busy|dnd> [message]", description: "Change your status and optional status message", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/roll", syntax: "/roll <dice>", description: "Roll dice (e.g. 1d20, 2d6+3)", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/bottle", syntax: "/bottle", description: "Spin the bottle in the current conversation", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/clear", syntax: "/clear", description: "Clear messages from the current conversation view", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/uptime", syntax: "/uptime", description: "Request server uptime and user statistics", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/ignore", syntax: "/ignore <character>", description: "Add a character to your ignore list", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/unignore", syntax: "/unignore <character>", description: "Remove a character from your ignore list", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/ignorelist", syntax: "/ignorelist", description: "Show your current ignore list", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/makeroom", syntax: "/makeroom <title>", description: "Create a new private room", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/oplist", syntax: "/oplist", description: "Request the operator list for the current channel", permission: CommandPermission::Everyone },
    CommandHelpEntry { name: "/warn", syntax: "/warn <message>", description: "Send a highlighted moderator warning in channel", permission: CommandPermission::RoomOp },
    CommandHelpEntry { name: "/kick", syntax: "/kick <character>", description: "Kick a user from the current channel", permission: CommandPermission::RoomOp },
    CommandHelpEntry { name: "/ban", syntax: "/ban <character>", description: "Ban a user from the current channel", permission: CommandPermission::RoomOp },
    CommandHelpEntry { name: "/unban", syntax: "/unban <character>", description: "Unban a user from the current channel", permission: CommandPermission::RoomOp },
    CommandHelpEntry { name: "/banlist", syntax: "/banlist", description: "Request the channel ban list", permission: CommandPermission::RoomOp },
    CommandHelpEntry { name: "/timeout", syntax: "/timeout <character>, <minutes>", description: "Temporarily ban a user from the channel", permission: CommandPermission::RoomOp },
    CommandHelpEntry { name: "/invite", syntax: "/invite <character>", description: "Invite a character to this private channel", permission: CommandPermission::RoomOp },
    CommandHelpEntry { name: "/setdescription", syntax: "/setdescription <bbcode>", description: "Update the channel description", permission: CommandPermission::RoomOp },
    CommandHelpEntry { name: "/setowner", syntax: "/setowner <character>", description: "Transfer channel ownership", permission: CommandPermission::RoomOwner },
    CommandHelpEntry { name: "/op", syntax: "/op <character>", description: "Promote a user to channel operator", permission: CommandPermission::RoomOwner },
    CommandHelpEntry { name: "/deop", syntax: "/deop <character>", description: "Demote a channel operator", permission: CommandPermission::RoomOwner },
    CommandHelpEntry { name: "/openroom", syntax: "/openroom", description: "Make a private room publicly listed", permission: CommandPermission::RoomOwner },
    CommandHelpEntry { name: "/closeroom", syntax: "/closeroom", description: "Make a private room invite-only", permission: CommandPermission::RoomOwner },
    CommandHelpEntry { name: "/setmode", syntax: "/setmode <chat|ads|both>", description: "Set channel chat/ads mode", permission: CommandPermission::RoomOwner },
    CommandHelpEntry { name: "/code", syntax: "/code", description: "Display/copy the channel [session] BBCode", permission: CommandPermission::RoomOwner },
    CommandHelpEntry { name: "/killchannel", syntax: "/killchannel", description: "Permanently destroy this channel", permission: CommandPermission::RoomOwner },
    CommandHelpEntry { name: "/greports", syntax: "/greports", description: "Fetch pending staff reports", permission: CommandPermission::ChannelMod },
    CommandHelpEntry { name: "/gkick", syntax: "/gkick <character>", description: "Globally kick a user from chat", permission: CommandPermission::ChatOp },
    CommandHelpEntry { name: "/gban", syntax: "/gban <character>", description: "Globally account-ban a user", permission: CommandPermission::ChatOp },
    CommandHelpEntry { name: "/gunban", syntax: "/gunban <character>", description: "Globally unban a user", permission: CommandPermission::ChatOp },
    CommandHelpEntry { name: "/gtimeout", syntax: "/gtimeout <character>, <minutes> <reason>", description: "Globally timeout a user", permission: CommandPermission::ChatOp },
    CommandHelpEntry { name: "/createchannel", syntax: "/createchannel <name>", description: "Create an official public channel", permission: CommandPermission::ChatOp },
    CommandHelpEntry { name: "/reward", syntax: "/reward <character>", description: "Award crown status to a character", permission: CommandPermission::Admin },
    CommandHelpEntry { name: "/gop", syntax: "/gop <character>", description: "Promote user to global ChatOp", permission: CommandPermission::Admin },
    CommandHelpEntry { name: "/gdeop", syntax: "/gdeop <character>", description: "Demote global ChatOp", permission: CommandPermission::Admin },
    CommandHelpEntry { name: "/scop", syntax: "/scop <character>", description: "Add super-channel mod", permission: CommandPermission::Admin },
    CommandHelpEntry { name: "/scdeop", syntax: "/scdeop <character>", description: "Remove super-channel mod", permission: CommandPermission::Admin },
    CommandHelpEntry { name: "/broadcast", syntax: "/broadcast <message>", description: "Send a server-wide broadcast", permission: CommandPermission::Admin },
    CommandHelpEntry { name: "/reloadconfig", syntax: "/reloadconfig [save]", description: "Reload server configuration", permission: CommandPermission::Admin },
    CommandHelpEntry { name: "/xyzzy", syntax: "/xyzzy <cmd> <arg>", description: "Admin debug command", permission: CommandPermission::Admin },
];

#[derive(Debug, Clone)]
pub enum ParsedCommandAction {
    SendProtocol(ClientCommand),
    OpenPrivate(String),
    CloseCurrent,
    ClearCurrent,
    ShowIgnoreList,
    ShowChannelCode,
    Info(String),
    Error(String),
}

pub fn is_action_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower == "/me" || lower.starts_with("/me ") || lower.starts_with("/me\n") || lower.starts_with("/me'")
}

pub fn is_warn_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower == "/warn" || lower.starts_with("/warn ") || lower.starts_with("/warn\n")
}

/// Returns true if input is an executable slash command (not `/me` or `/warn`, which are sent as chat text).
pub fn is_slash_command(text: &str) -> bool {
    text.starts_with('/') && !is_action_text(text) && !is_warn_text(text)
}

/// Detects accidental leading whitespace before a known slash command (Horizon's `indentedCommandName`).
pub fn indented_command_name(text: &str) -> Option<String> {
    if !text.starts_with(char::is_whitespace) {
        return None;
    }
    let trimmed = text.trim_start();
    if !trimmed.starts_with('/') {
        return None;
    }
    let cmd = trimmed
        .split_whitespace()
        .next()?
        .to_ascii_lowercase();
    if COMMAND_HELP.iter().any(|c| c.name == cmd) || cmd == "/elf" {
        Some(cmd)
    } else {
        None
    }
}

fn unquote_char(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

/// Parse a slash command string into an actionable `ParsedCommandAction`.
pub fn parse_slash_command(
    input: &str,
    context: CommandContext,
    channel_id: Option<&str>,
    pm_partner: Option<&str>,
) -> ParsedCommandAction {
    let trimmed = input.trim();
    let (cmd_raw, rest) = match trimmed.find(char::is_whitespace) {
        Some(idx) => (&trimmed[..idx], trimmed[idx..].trim()),
        None => (trimmed, ""),
    };
    let cmd = cmd_raw.to_ascii_lowercase();

    let require_channel = || -> Result<String, ParsedCommandAction> {
        if context != CommandContext::Channel {
            return Err(ParsedCommandAction::Error(format!(
                "{cmd} can only be used inside a channel."
            )));
        }
        channel_id
            .map(String::from)
            .ok_or_else(|| ParsedCommandAction::Error("No active channel.".into()))
    };

    match cmd.as_str() {
        "/join" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /join <channel>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Jch {
                    channel: rest.to_string(),
                })
            }
        }
        "/close" => {
            if context == CommandContext::Console {
                ParsedCommandAction::Error("Cannot close the Console tab.".into())
            } else {
                ParsedCommandAction::CloseCurrent
            }
        }
        "/priv" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /priv <character>".into())
            } else {
                ParsedCommandAction::OpenPrivate(unquote_char(rest))
            }
        }
        "/uptime" => ParsedCommandAction::SendProtocol(ClientCommand::Upt),
        "/clear" => ParsedCommandAction::ClearCurrent,
        "/status" => {
            let (st_str, msg) = match rest.find(char::is_whitespace) {
                Some(idx) => (&rest[..idx], rest[idx..].trim()),
                None => (rest, ""),
            };
            let status = match st_str.to_ascii_lowercase().as_str() {
                "online" => Status::Online,
                "looking" => Status::Looking,
                "away" => Status::Away,
                "busy" => Status::Busy,
                "dnd" => Status::Dnd,
                _ => {
                    return ParsedCommandAction::Error(
                        "Usage: /status <online|looking|away|busy|dnd> [message]".into(),
                    );
                }
            };
            if msg.len() > 255 {
                return ParsedCommandAction::Error(
                    "Status message cannot exceed 255 UTF-8 bytes.".into(),
                );
            }
            ParsedCommandAction::SendProtocol(ClientCommand::Sta {
                status,
                statusmsg: msg.to_string(),
            })
        }
        "/roll" => {
            if rest.is_empty() {
                return ParsedCommandAction::Error("Usage: /roll <dice> (e.g. 1d20)".into());
            }
            if rest.eq_ignore_ascii_case("inf") {
                return ParsedCommandAction::Info("You rolled ∞. The universe trembles.".into());
            }
            match context {
                CommandContext::Channel => match require_channel() {
                    Ok(channel) => ParsedCommandAction::SendProtocol(ClientCommand::RllChannel {
                        channel,
                        dice: rest.to_string(),
                    }),
                    Err(e) => e,
                },
                CommandContext::Private => match pm_partner {
                    Some(recipient) => ParsedCommandAction::SendProtocol(ClientCommand::RllPrivate {
                        recipient: recipient.to_string(),
                        dice: rest.to_string(),
                    }),
                    None => ParsedCommandAction::Error("No PM recipient.".into()),
                },
                CommandContext::Console => {
                    ParsedCommandAction::Error("/roll cannot be used in Console.".into())
                }
            }
        }
        "/bottle" => match context {
            CommandContext::Channel => match require_channel() {
                Ok(channel) => ParsedCommandAction::SendProtocol(ClientCommand::RllChannel {
                    channel,
                    dice: "bottle".into(),
                }),
                Err(e) => e,
            },
            CommandContext::Private => match pm_partner {
                Some(recipient) => ParsedCommandAction::SendProtocol(ClientCommand::RllPrivate {
                    recipient: recipient.to_string(),
                    dice: "bottle".into(),
                }),
                None => ParsedCommandAction::Error("No PM recipient.".into()),
            },
            CommandContext::Console => {
                ParsedCommandAction::Error("/bottle cannot be used in Console.".into())
            }
        },
        "/ignore" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /ignore <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::IgnAdd {
                    character: unquote_char(rest),
                })
            }
        }
        "/unignore" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /unignore <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::IgnDelete {
                    character: unquote_char(rest),
                })
            }
        }
        "/ignorelist" => ParsedCommandAction::ShowIgnoreList,
        "/makeroom" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /makeroom <room title>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Ccr {
                    channel: rest.to_string(),
                })
            }
        }
        "/oplist" => match require_channel() {
            Ok(channel) => ParsedCommandAction::SendProtocol(ClientCommand::Col { channel }),
            Err(e) => e,
        },
        "/elf" => ParsedCommandAction::Info(
            "Elf Fact: F-Chat RS runs natively in Rust with zero Electron RAM overhead!".into(),
        ),

        // Channel Op / Owner commands
        "/kick" => match require_channel() {
            Ok(channel) if !rest.is_empty() => {
                ParsedCommandAction::SendProtocol(ClientCommand::Cku {
                    channel,
                    character: unquote_char(rest),
                })
            }
            Ok(_) => ParsedCommandAction::Error("Usage: /kick <character>".into()),
            Err(e) => e,
        },
        "/ban" => match require_channel() {
            Ok(channel) if !rest.is_empty() => {
                ParsedCommandAction::SendProtocol(ClientCommand::Cbu {
                    channel,
                    character: unquote_char(rest),
                })
            }
            Ok(_) => ParsedCommandAction::Error("Usage: /ban <character>".into()),
            Err(e) => e,
        },
        "/unban" => match require_channel() {
            Ok(channel) if !rest.is_empty() => {
                ParsedCommandAction::SendProtocol(ClientCommand::Cub {
                    channel,
                    character: unquote_char(rest),
                })
            }
            Ok(_) => ParsedCommandAction::Error("Usage: /unban <character>".into()),
            Err(e) => e,
        },
        "/banlist" => match require_channel() {
            Ok(channel) => ParsedCommandAction::SendProtocol(ClientCommand::Cbl { channel }),
            Err(e) => e,
        },
        "/timeout" => match require_channel() {
            Ok(channel) => {
                let Some((char_part, len_part)) = rest.split_once(',') else {
                    return ParsedCommandAction::Error(
                        "Usage: /timeout <character>, <minutes>".into(),
                    );
                };
                let Ok(length) = len_part.trim().parse::<u32>() else {
                    return ParsedCommandAction::Error("Timeout length must be a positive number.".into());
                };
                if length < 1 {
                    return ParsedCommandAction::Error("Timeout length must be >= 1 minute.".into());
                }
                ParsedCommandAction::SendProtocol(ClientCommand::Ctu {
                    channel,
                    character: unquote_char(char_part),
                    length,
                })
            }
            Err(e) => e,
        },
        "/invite" => match require_channel() {
            Ok(channel) if !rest.is_empty() => {
                ParsedCommandAction::SendProtocol(ClientCommand::Ciu {
                    channel,
                    character: unquote_char(rest),
                })
            }
            Ok(_) => ParsedCommandAction::Error("Usage: /invite <character>".into()),
            Err(e) => e,
        },
        "/setdescription" => match require_channel() {
            Ok(channel) => ParsedCommandAction::SendProtocol(ClientCommand::Cds {
                channel,
                description: rest.to_string(),
            }),
            Err(e) => e,
        },
        "/setowner" => match require_channel() {
            Ok(channel) if !rest.is_empty() => {
                ParsedCommandAction::SendProtocol(ClientCommand::Cso {
                    channel,
                    character: unquote_char(rest),
                })
            }
            Ok(_) => ParsedCommandAction::Error("Usage: /setowner <character>".into()),
            Err(e) => e,
        },
        "/op" => match require_channel() {
            Ok(channel) if !rest.is_empty() => {
                ParsedCommandAction::SendProtocol(ClientCommand::Coa {
                    channel,
                    character: unquote_char(rest),
                })
            }
            Ok(_) => ParsedCommandAction::Error("Usage: /op <character>".into()),
            Err(e) => e,
        },
        "/deop" => match require_channel() {
            Ok(channel) if !rest.is_empty() => {
                ParsedCommandAction::SendProtocol(ClientCommand::Cor {
                    channel,
                    character: unquote_char(rest),
                })
            }
            Ok(_) => ParsedCommandAction::Error("Usage: /deop <character>".into()),
            Err(e) => e,
        },
        "/closeroom" => match require_channel() {
            Ok(channel) => ParsedCommandAction::SendProtocol(ClientCommand::Rst {
                channel,
                public: false,
            }),
            Err(e) => e,
        },
        "/openroom" => match require_channel() {
            Ok(channel) => ParsedCommandAction::SendProtocol(ClientCommand::Rst {
                channel,
                public: true,
            }),
            Err(e) => e,
        },
        "/setmode" => match require_channel() {
            Ok(channel) => {
                let mode = match rest.to_ascii_lowercase().as_str() {
                    "chat" => ChannelMode::Chat,
                    "ads" => ChannelMode::Ads,
                    "both" => ChannelMode::Both,
                    _ => {
                        return ParsedCommandAction::Error(
                            "Usage: /setmode <chat|ads|both>".into(),
                        );
                    }
                };
                ParsedCommandAction::SendProtocol(ClientCommand::Rmo { channel, mode })
            }
            Err(e) => e,
        },
        "/code" => match require_channel() {
            Ok(_) => ParsedCommandAction::ShowChannelCode,
            Err(e) => e,
        },
        "/killchannel" => match require_channel() {
            Ok(channel) => ParsedCommandAction::SendProtocol(ClientCommand::Kic { channel }),
            Err(e) => e,
        },

        // Global Mod / ChatOp / Admin commands
        "/greports" => ParsedCommandAction::SendProtocol(ClientCommand::Pcr),
        "/gkick" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /gkick <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Kik {
                    character: unquote_char(rest),
                })
            }
        }
        "/gban" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /gban <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Acb {
                    character: unquote_char(rest),
                })
            }
        }
        "/gunban" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /gunban <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Unb {
                    character: unquote_char(rest),
                })
            }
        }
        "/gtimeout" => {
            let Some((char_part, tail)) = rest.split_once(',') else {
                return ParsedCommandAction::Error(
                    "Usage: /gtimeout <character>, <minutes> <reason>".into(),
                );
            };
            let tail = tail.trim();
            let (time_str, reason) = match tail.find(char::is_whitespace) {
                Some(idx) => (&tail[..idx], tail[idx..].trim()),
                None => (tail, ""),
            };
            let Ok(time) = time_str.parse::<u32>() else {
                return ParsedCommandAction::Error("Timeout must be a positive integer.".into());
            };
            if time < 1 || reason.is_empty() {
                return ParsedCommandAction::Error(
                    "Usage: /gtimeout <character>, <minutes> <reason>".into(),
                );
            }
            ParsedCommandAction::SendProtocol(ClientCommand::Tmo {
                character: unquote_char(char_part),
                time,
                reason: reason.to_string(),
            })
        }
        "/createchannel" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /createchannel <name>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Crc {
                    channel: rest.to_string(),
                })
            }
        }
        "/reward" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /reward <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Rwd {
                    character: unquote_char(rest),
                })
            }
        }
        "/gop" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /gop <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Aop {
                    character: unquote_char(rest),
                })
            }
        }
        "/gdeop" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /gdeop <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Dop {
                    character: unquote_char(rest),
                })
            }
        }
        "/scop" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /scop <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Scp {
                    add: true,
                    character: unquote_char(rest),
                })
            }
        }
        "/scdeop" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /scdeop <character>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Scp {
                    add: false,
                    character: unquote_char(rest),
                })
            }
        }
        "/broadcast" => {
            if rest.is_empty() {
                ParsedCommandAction::Error("Usage: /broadcast <message>".into())
            } else {
                ParsedCommandAction::SendProtocol(ClientCommand::Bro {
                    message: rest.to_string(),
                })
            }
        }
        "/reloadconfig" => {
            let save = if rest.eq_ignore_ascii_case("save") {
                Some("save".to_string())
            } else {
                None
            };
            ParsedCommandAction::SendProtocol(ClientCommand::Rld { save })
        }
        "/xyzzy" => {
            let (c, arg) = match rest.find(char::is_whitespace) {
                Some(idx) => (&rest[..idx], rest[idx..].trim()),
                None => (rest, ""),
            };
            ParsedCommandAction::SendProtocol(ClientCommand::Zzz {
                command: c.to_string(),
                arg: arg.to_string(),
            })
        }
        _ => ParsedCommandAction::Error(format!("Unknown command: {cmd}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slash_commands() {
        assert!(!is_slash_command("/me waves"));
        assert!(!is_slash_command("/warn stop"));
        assert!(is_slash_command("/join Frontpage"));
        assert_eq!(indented_command_name("  /me hi"), Some("/me".into()));

        match parse_slash_command(
            "/timeout Alice, 15",
            CommandContext::Channel,
            Some("adh-1"),
            None,
        ) {
            ParsedCommandAction::SendProtocol(ClientCommand::Ctu {
                channel,
                character,
                length,
            }) => {
                assert_eq!(channel, "adh-1");
                assert_eq!(character, "Alice");
                assert_eq!(length, 15);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
