export type AgentPaneRestartRefusal =
  /** Not a live terminal of this host's own (an SSH relay or another server's pane). */
  | 'not_local'
  /** A client viewing the pane would be left on a dead pane by an older Orca. */
  | 'viewer_cannot_follow'
  | 'no_resume_command'
  | 'busy'
  /** The saved layout gives the pane to another terminal or lacks its tab: the binding retire after
   *  the stop would refuse, leaving no replacement. */
  | 'saved_layout_differs'
  /** The stop was sent but its exit unconfirmed: the terminal may still end, with no replacement. */
  | 'stop_failed'
  /** No terminal took the stopped pane. Its next start opens a shell. */
  | 'create_failed'

export type AgentPaneRestartResult =
  | { ok: true; ptyId: string; keptOldAccount?: true; followupAccepted?: Promise<boolean> }
  | { ok: false; reason: AgentPaneRestartRefusal }
