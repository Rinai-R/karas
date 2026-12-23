export const BOT_HOME_DISPATCHES_SQL = `
CREATE TABLE IF NOT EXISTS bot_home_dispatches (
  dispatch_id TEXT PRIMARY KEY REFERENCES dispatch_contexts(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL,
  generation INTEGER NOT NULL,
  creator_handle TEXT NOT NULL,
  creator_incarnation TEXT NOT NULL,
  run_id TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS bot_home_outstanding_reports ON bot_home_events(source_key)
  WHERE source='worker' AND accepted_at IS NULL;`

export type BotTerminalOrigin = {
  botId: string
  generation: number
  incarnation: string
}

// A new Home generation can read an older dispatch. Changing the Run's consumer fences it.
export const TERMINAL_DIRECT = `o.creator_session_id IS NULL AND o.creator_dispatch_id IS NULL
 AND d.creator_karas_session_id IS NULL AND d.creator_dispatch_id IS NULL AND d.depth=1
 AND d.creator_handle=h.creator_handle AND d.run_id=h.run_id AND h.dispatch_id=d.id
 AND d.acts_for IS NULL AND d.starter_person='owner' AND d.creator_turn_source IS NULL
 AND runs.id=h.run_id AND runs.legacy=0 AND runs.consumer_generation=o.run_generation
 AND runs.coordinator_handle=h.creator_handle AND runs.coordinator_pane_key=d.creator_pane_key
 AND (runs.coordinator_karas_session_id IS NULL OR runs.coordinator_karas_session_id_generation IS NOT runs.consumer_generation)
 AND NOT EXISTS (SELECT 1 FROM peer_runs WHERE run_id=runs.id)
 AND NOT EXISTS (SELECT 1 FROM worker_terminal_resources t WHERE t.process_incarnation=h.creator_incarnation)`

// Run in worker_report_origin after it snapshots the Run generation. The private input never
// becomes part of the Dispatch projection or survives the statement, including for nested workers.
export const CAPTURE_BOT_HOME_DISPATCH = `
  INSERT INTO bot_home_dispatches
    (dispatch_id, bot_id, generation, creator_handle, creator_incarnation, run_id)
    SELECT d.id, json_extract(NEW.creator_bot_home,'$.botId'),
      json_extract(NEW.creator_bot_home,'$.generation'), d.creator_handle, h.creator_incarnation, d.run_id
    FROM dispatch_contexts d
    JOIN worker_report_origins o ON o.dispatch_id=d.id JOIN runs ON runs.id=d.run_id
    JOIN (SELECT NEW.id AS dispatch_id, NEW.run_id AS run_id, NEW.creator_handle AS creator_handle,
      json_extract(NEW.creator_bot_home,'$.incarnation') AS creator_incarnation) h ON h.dispatch_id=d.id
    WHERE NEW.creator_bot_home IS NOT NULL AND d.id=NEW.id AND ${TERMINAL_DIRECT};
  UPDATE dispatch_contexts SET creator_bot_home=NULL WHERE NEW.creator_bot_home IS NOT NULL AND id=NEW.id;`
