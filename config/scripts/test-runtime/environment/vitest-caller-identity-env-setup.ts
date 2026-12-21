// Clear the launching terminal’s inherited Karas identity so test branches depend on fixture env, not which agent launched runner.
// Clear the launching terminal's identity too: macOS /etc/zshrc and /etc/bashrc source /etc/{zsh,bash}rc_$TERM_PROGRAM.
for (const name of [
  'KARAS_AGENT_SESSION_ID',
  'KARAS_STRUCTURED_SESSION',
  'KARAS_WORKTREE_ID',
  'KARAS_WORKSPACE_ID',
  'KARAS_RUNTIME_SOURCE_ID',
  'KARAS_RUNTIME_SOURCE_INCARNATION',
  'KARAS_RUNTIME_SOURCE_PROFILE_PATH',
  'TERM_PROGRAM',
  'TERM_PROGRAM_VERSION',
  'TERM_SESSION_ID'
]) {
  delete process.env[name]
}
