export function resolveDiagnosticBuildTokenEndpoint(): string | null {
  const endpoint =
    typeof KARAS_DIAGNOSTICS_TOKEN_URL === 'undefined' ? null : KARAS_DIAGNOSTICS_TOKEN_URL
  return typeof endpoint === 'string' && endpoint.length > 0 ? endpoint : null
}

export function resolveDiagnosticBuildIdentity(): 'stable' | 'rc' | null {
  const ident = typeof KARAS_BUILD_IDENTITY === 'undefined' ? null : KARAS_BUILD_IDENTITY
  return ident === 'stable' || ident === 'rc' ? ident : null
}

export function resolveDiagnosticTokenEndpoint(): string | null {
  // Remote diagnostic bundle uploads are disabled in this local-first build; local preview remains available.
  return null
}

export function resolveDiagnosticOrcaChannel(): 'stable' | 'rc' | 'dev' {
  const ident = resolveDiagnosticBuildIdentity()
  if (ident === 'stable' || ident === 'rc') {
    return ident
  }
  return 'dev'
}
