use rusqlite::{Connection, Transaction};

use crate::error::{Error, Result};
use crate::search;

struct Migration {
    script: &'static str,
    after: Option<fn(&Transaction<'_>) -> Result<()>>,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        script: include_str!("migrations/0001_initial.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0002_delta_and_meta.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0003_previews_avatars_folders.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0004_images_and_search.sql"),
        after: Some(search::backfill),
    },
    Migration {
        script: include_str!("migrations/0005_team_layout.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0006_presence.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0007_sender_application.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0008_activity.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0009_muted.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0010_name_lookup_indexes.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0011_message_links.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0012_outbox_drafts.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0013_message_subject.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0014_folder_expanded.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0015_channel_tabs.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0016_channel_notifications.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0017_agents.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0018_agent_rich_proposals.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0019_messages_by_sender.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0020_call_events.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0021_recording_events.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0022_read_horizons.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0023_channel_mentions.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0024_message_importance.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0025_float_message_ids.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0026_channel_read_until.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0027_team_rights.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0028_chat_preview_at.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0029_departed_names.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0030_chat_time_without_departures.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0031_agent_meeting_proposals.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0032_external_people.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0033_full_chat_refresh_for_external_people.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0034_agent_proposal_subject.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0035_chat_picture.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0036_calendar_events.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0037_chat_history_by_link.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0038_chat_line_never_known.sql"),
        after: None,
    },
    Migration {
        script: include_str!("migrations/0039_message_policy_violation.sql"),
        after: Some(ensure_policy_violation_and_proposal_subject),
    },
];

fn has_column(transaction: &Transaction<'_>, table: &str, column: &str) -> Result<bool> {
    let mut statement = transaction.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn ensure_policy_violation_and_proposal_subject(transaction: &Transaction<'_>) -> Result<()> {
    if !has_column(transaction, "messages", "policy_violation")? {
        transaction.execute_batch("ALTER TABLE messages ADD COLUMN policy_violation TEXT;")?;
    }
    if !has_column(transaction, "agent_proposals", "subject")? {
        transaction.execute_batch("ALTER TABLE agent_proposals ADD COLUMN subject TEXT;")?;
    }
    // Pre-v0.9.0 fork databases already reached user_version 37 for policy_violation and therefore
    // skipped upstream's 0037_chat_history_by_link.sql; re-applying its idempotent UPDATE here
    // ensures they get full chat history paging too.
    transaction.execute_batch(include_str!("migrations/0037_chat_history_by_link.sql"))?;
    Ok(())
}

pub fn latest_version() -> i64 {
    MIGRATIONS.len() as i64
}

pub fn migrate(connection: &mut Connection) -> Result<()> {
    let found: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if found > latest_version() {
        return Err(Error::SchemaTooNew {
            found,
            supported: latest_version(),
        });
    }
    for (index, migration) in MIGRATIONS.iter().enumerate().skip(found as usize) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(migration.script)?;
        if let Some(after) = migration.after {
            after(&transaction)?;
        }
        transaction.pragma_update(None, "user_version", index as i64 + 1)?;
        transaction.commit()?;
    }
    Ok(())
}
