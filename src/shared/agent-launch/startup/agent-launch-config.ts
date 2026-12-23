import * as z from 'zod'
import { lazyZodSchema } from '../../schema/lazy-zod-schema'

export type AgentLaunchConfig = {
  agentCommand?: string
  agentArgs: string
  agentEnv: Record<string, string>
  ompResumeFilePath?: string
}

export function buildAgentLaunchConfig(args: {
  agentCommand?: string | null
  agentArgs?: string | null
  agentEnv?: Record<string, string> | null
  ompResumeFilePath?: string | null
}): AgentLaunchConfig {
  return {
    ...(args.agentCommand?.trim() ? { agentCommand: args.agentCommand } : {}),
    agentArgs: args.agentArgs ?? '',
    // Startup env may contain prompt/pane transport; copy only managed launch inputs.
    agentEnv: args.agentEnv ? { ...args.agentEnv } : {},
    ...(args.ompResumeFilePath?.trim() ? { ompResumeFilePath: args.ompResumeFilePath.trim() } : {})
  }
}

export function copyLaunchConfig(config: AgentLaunchConfig): AgentLaunchConfig {
  return {
    ...(config.agentCommand ? { agentCommand: config.agentCommand } : {}),
    agentArgs: config.agentArgs,
    agentEnv: { ...config.agentEnv },
    ...(config.ompResumeFilePath ? { ompResumeFilePath: config.ompResumeFilePath } : {})
  }
}

export function launchConfigsEqual(
  a: AgentLaunchConfig | undefined,
  b: AgentLaunchConfig | undefined
): boolean {
  if (a === undefined || b === undefined) {
    return a === b
  }
  if (
    a.agentCommand !== b.agentCommand ||
    a.agentArgs !== b.agentArgs ||
    a.ompResumeFilePath !== b.ompResumeFilePath
  ) {
    return false
  }
  const aKeys = Object.keys(a.agentEnv)
  const bKeys = Object.keys(b.agentEnv)
  return aKeys.length === bKeys.length && aKeys.every((key) => a.agentEnv[key] === b.agentEnv[key])
}

function hasUnsafeLaunchEnvChars(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i)
    if (code <= 0x1f || code === 0x7f) {
      return true
    }
  }
  return false
}

function isUnsafeObjectKey(value: string): boolean {
  return value === '__proto__' || value === 'constructor' || value === 'prototype'
}

const agentLaunchEnvSchema = lazyZodSchema(() =>
  z.preprocess(
    (raw) => {
      if (raw == null || typeof raw !== 'object' || Array.isArray(raw)) {
        return undefined
      }
      const cleaned: Record<string, string> = Object.create(null)
      for (const [key, value] of Object.entries(raw as Record<string, unknown>)) {
        const trimmedKey = key.trim()
        if (
          trimmedKey.length === 0 ||
          isUnsafeObjectKey(trimmedKey) ||
          trimmedKey.includes('=') ||
          hasUnsafeLaunchEnvChars(trimmedKey) ||
          typeof value !== 'string' ||
          value.includes('\0')
        ) {
          return undefined
        }
        cleaned[trimmedKey] = value
      }
      return { ...cleaned }
    },
    z.record(z.string(), z.string())
  )
)

export const agentLaunchConfigBaseSchema = lazyZodSchema(() =>
  z.object({
    agentCommand: z.string().optional(),
    agentArgs: z.string(),
    agentEnv: agentLaunchEnvSchema,
    // AI Vault scans arbitrary OMP roots; retain the exact resume locator for explicit launches.
    ompResumeFilePath: z
      .string()
      .trim()
      .min(1)
      .max(32 * 1024)
      .refine((value) => !hasUnsafeLaunchEnvChars(value))
      .optional()
  })
)

export const agentLaunchConfigSchema = lazyZodSchema(() =>
  agentLaunchConfigBaseSchema.optional().catch(undefined)
)
