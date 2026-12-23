import { expect, it } from 'vitest'
import { getTerminalPaneSearchEntries } from './terminal-search'

it.each([
  {
    hosts: 'a Windows desktop scoped to a Linux host',
    isLocalWindowsHost: true,
    isWindowsTerminalHost: false,
    shells: ['Default shell']
  },
  {
    hosts: 'a web client paired to a Windows server',
    isLocalWindowsHost: true,
    isWindowsTerminalHost: true,
    shells: ['Default shell']
  },
  {
    hosts: 'a macOS desktop scoped to a Windows host',
    isLocalWindowsHost: false,
    isWindowsTerminalHost: true,
    shells: ['Default shell', 'Windows shell']
  }
])('indexes the Windows shell settings for $hosts', ({ shells, ...hosts }) => {
  const titles = getTerminalPaneSearchEntries({ isWindows: false, isMac: false, ...hosts }).map(
    (entry) => entry.title
  )

  expect(titles.filter((title) => /^(Default|Windows) shell$/.test(title))).toEqual(shells)
  expect(titles).toContain('PowerShell version')
})

it('indexes only the POSIX shell setting for a macOS desktop scoped to a Linux host', () => {
  const titles = getTerminalPaneSearchEntries({
    isWindows: false,
    isMac: true,
    isLocalWindowsHost: false,
    isWindowsTerminalHost: false
  }).map((entry) => entry.title)

  expect(titles).toContain('Default shell')
  expect(titles).not.toContain('PowerShell version')
})
