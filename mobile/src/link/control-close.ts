import type { CloseSource } from './diagnostics'

export function controlCloseSource(reason?: string, code?: number): CloseSource {
  if (!reason) {
    return 'local-close'
  }
  if (reason === 'HEARTBEAT_TIMEOUT' || reason === 'CONNECTION_TIMEOUT') {
    return 'local-timeout'
  }
  if (reason === 'AUTH_INVALID' || reason === 'DEVICE_REVOKED') {
    return 'auth-rejected'
  }
  return code === 1000 || reason === 'CONNECTION_REPLACED' ? 'remote-close' : 'control-lost'
}

export function controlError(code: unknown): string {
  switch (code) {
    case 'DEVICE_REVOKED':
    case 'CONNECTION_REPLACED':
    case 'UNSUPPORTED_VERSION':
    case 'HOST_OFFLINE':
    case 'MEMBERSHIP_REQUIRED':
      return code
    default:
      return 'CONNECTION_FAILED'
  }
}

export function classifyControlClose(code = 1006, reason = '') {
  const detail = reason.trim()
  if (code === 4003) {
    return 'replaced'
  }
  if (code === 4004) {
    return 'revoked'
  }
  if (code === 1013 && detail === 'rediscover gateway') {
    return 'rediscover'
  }
  if ([4001, 4009, 1013].includes(code) && detail === 'server shutdown') {
    return 'shutdown'
  }
  if (
    (code === 4009 && detail === 'heartbeat timeout') ||
    (code === 4001 && detail === 'CONNECTION_FAILED')
  ) {
    return 'heartbeat'
  }
  if (code === 4002 && detail === 'recovery authorization rejected') {
    return 'rejected'
  }
  if (
    code === 4002 ||
    (code === 4001 && (detail === 'AUTH_INVALID' || detail === 'TOKEN_EXPIRED'))
  ) {
    return 'refresh'
  }
  if ([1000, 1001, 1006, 1011, 1012, 1013].includes(code)) {
    return 'transient'
  }
  return 'rejected'
}
