import { describe, expect, it } from 'vitest'
import { panelShown } from '../../app-rail/sidebar-panels'

describe('sidebar Mobile item visibility', () => {
  it('stays hidden before settings load and when no choice is saved', () => {
    expect(panelShown('mobile', null)).toBe(false)
    expect(panelShown('mobile', undefined)).toBe(false)
    expect(panelShown('mobile', {})).toBe(false)
  })

  it('follows a saved choice', () => {
    expect(panelShown('mobile', { showMobileButton: true })).toBe(true)
    expect(panelShown('mobile', { showMobileButton: false })).toBe(false)
  })
})
