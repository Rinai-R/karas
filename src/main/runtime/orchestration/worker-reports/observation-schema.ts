// A failed write can roll back both settlement and mail. Keep only the source identity for replay.
export const WORKER_FAILURE_OBSERVATIONS_SQL = `
CREATE TABLE IF NOT EXISTS worker_failure_observations (
  sequence INTEGER PRIMARY KEY AUTOINCREMENT,
  dispatch_id TEXT NOT NULL,
  session_id TEXT NOT NULL,
  request_id TEXT NOT NULL,
  remote INTEGER NOT NULL,
  sender TEXT NOT NULL,
  agent TEXT NOT NULL,
  generation INTEGER,
  lease TEXT NOT NULL,
  retry_at INTEGER NOT NULL DEFAULT 0,
  UNIQUE(dispatch_id, session_id, request_id)
);
CREATE INDEX IF NOT EXISTS worker_failure_retry ON worker_failure_observations(retry_at, sequence);
`
