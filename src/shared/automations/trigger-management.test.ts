import { expect, it } from 'vitest'
import { ZodError } from 'zod'
import { triggerRequestSchema } from './trigger-management'

function configureWatch(repository: string, prNumber: number) {
  return triggerRequestSchema.parse({
    op: 'configure',
    id: 'builtin:loop',
    patch: { repository, prNumber }
  })
}

it('accepts dot-prefixed repositories and the largest GraphQL PR number', () => {
  expect(configureWatch(' acme_team/.github ', 2_147_483_647)).toMatchObject({
    patch: { repository: 'acme_team/.github', prNumber: 2_147_483_647 }
  })
})

it.each(['-acme/widgets', '_acme/widgets', 'acme/.', 'acme/..', 'acme/widgets/extra', 'acme/'])(
  'rejects invalid repository %s when configuring a watch',
  (repository) => {
    expect(() => configureWatch(repository, 1)).toThrow(ZodError)
  }
)

it.each([0, 1.5, 2_147_483_648])(
  'rejects invalid PR number %s when configuring a watch',
  (prNumber) => {
    expect(() => configureWatch('acme/widgets', prNumber)).toThrow(ZodError)
  }
)
