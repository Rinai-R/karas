// Author typings for the `orca` object a `trusted-worker` plugin's `activate(orca)` receives.
// Type-only: `import type { OrcaWorkerApi } from 'orca/worker'`; there is no runtime module.
// Mirrors src/main/plugins/workers/plugin-host-runtime.ts (checked by plugin-worker-typings.test.ts).

declare module 'orca/worker' {
  import type {
    Disposable,
    HostApi,
    HostApiVersion,
    JsonValue,
    PluginEventName,
    PluginEvents,
    PluginHookName,
    PluginHooks,
    PluginPanelEvents,
    PluginRequestInput,
    PluginRequestOutput,
    PluginRequests,
    SecretsApi,
    SettingsApi,
    StorageApi,
    Undeclared
  } from 'orca/host'

  export type {
    Disposable,
    HostCallError,
    HostErrorCode,
    JsonValue,
    PluginEventName,
    PluginEvents,
    PluginHookName,
    PluginHooks
  } from 'orca/host'

  /** `signal` aborts when Karas stops waiting for the command. */
  export type CommandContext = { signal: AbortSignal }
  /** The open panel or editor that asked; `id` stays the same while it stays open. */
  export type PanelCaller = { id: string; surface: 'panel' | 'editor'; contributionId: string }
  /** `signal` aborts when the request times out or its panel closes. */
  export type PanelRequestContext = { panel: PanelCaller; signal: AbortSignal }
  export type PanelsApi = {
    /** Answers a panel's `plugin.request(name, input)` with a JSON value. A thrown error whose
     *  `code` is a host error code (`invalid_params`, `conflict`, ...) reaches the panel with it;
     *  any other is `action_failed`. */
    handle<K extends keyof PluginRequests>(
      name: K,
      handler: (
        input: PluginRequestInput<K>,
        context: PanelRequestContext
      ) => PluginRequestOutput<K> | Promise<PluginRequestOutput<K>>
    ): Disposable
    handle<N extends string>(
      name: Undeclared<N, PluginRequests>,
      handler: (input: JsonValue | undefined, context: PanelRequestContext) => unknown
    ): Disposable
    /** To every open panel of this plugin, or one (`panel` from a request's context). Fire and
     *  forget: at most 256 KiB, 200 per 10 s. */
    post<K extends keyof PluginPanelEvents>(
      event: K,
      payload: PluginPanelEvents[K],
      options?: { panel?: string }
    ): void
    post<N extends string>(
      event: Undeclared<N, PluginPanelEvents>,
      payload?: JsonValue,
      options?: { panel?: string }
    ): void
  }
  const hookContinue: unique symbol
  /** What `next(event)` returns; return it to let the chain go on. */
  export type HookContinue = { readonly [hookContinue]: true }
  export type HookHandler<H extends PluginHookName> = (
    event: PluginHooks[H]['event'],
    next: (event?: PluginHooks[H]['event']) => HookContinue
  ) =>
    | HookContinue
    | PluginHooks[H]['result']
    | void
    | Promise<HookContinue | PluginHooks[H]['result'] | void>
  /** The host assigns the source, receipt time and trust. Plugin events run in shadow mode. */
  export type TriggerEvent = {
    eventType: string
    dedupeKey: string
    convKey: string
    payload: Record<string, JsonValue>
  }
  export type TriggerContext = {
    instanceId: string
    config: Record<string, string | number | boolean | string[]>
    cursor: string | null
    signal: AbortSignal
  }
  export type TriggerBatch = { cursor: string; events: TriggerEvent[] }
  export type TriggerPushContext = TriggerContext & {
    emit(event: TriggerEvent, cursor?: string): Promise<void>
  }
  export type TriggersApi = {
    /** Polls one configured instance of a declared pull stream. */
    pull(
      id: string,
      handler: (context: TriggerContext) => TriggerBatch | Promise<TriggerBatch>
    ): Disposable
    /** Starts a declared push stream. Release its resources when context.signal aborts. */
    push(id: string, handler: (context: TriggerPushContext) => void | Promise<void>): Disposable
  }
  export type OrcaWorkerApi = {
    readonly api: HostApiVersion
    readonly commands: {
      /** A string result is shown as-is in Karas; anything else as JSON. */
      register(
        commandId: string,
        handler: (args: unknown, context: CommandContext) => unknown
      ): Disposable
    }
    readonly events: {
      /** Only events listed in the manifest's `contributes.events` arrive. */
      on<E extends PluginEventName>(
        event: E,
        handler: (payload: PluginEvents[E]) => void | Promise<void>
      ): Disposable
    }
    readonly hooks: {
      /** Only hooks listed in `contributes.hooks` run. Return `next(event)` to go on (with the
       *  fields the hook allows changed), a result such as `{ deny: reason }` to stop, or nothing
       *  to pass. Plugins run in turn, then Karas acts; past 2 s, or on a throw, Karas carries on as
       *  if this plugin passed and logs it. */
      on<H extends PluginHookName>(hook: H, handler: HookHandler<H>): Disposable
    }
    readonly triggers: TriggersApi
    readonly host: HostApi<'worker'>
    /** This plugin's panels and custom editors. */
    readonly panels: PanelsApi
    /** Same store as panels' `storage` (`storage:own`); `onDidChange` hears their writes too. */
    readonly storage: StorageApi
    /** `settings:own`; `onDidChange` also hears the person changing them in Settings. */
    readonly settings: SettingsApi
    /** `secrets:own`. */
    readonly secrets: SecretsApi
    /** Consented capability kinds; informational, the host re-checks every call. */
    readonly grantedCapabilities: readonly string[]
    /** Lands in `karas plugin logs`. */
    log(message: string): void
  }
  /** A worker's `main` must export it as the DEFAULT export (`export default function
   *  activate(orca)`); Karas calls it once when the worker starts and never calls a named
   *  `activate`. An optional `export function deactivate()` is awaited, for up to 2 seconds,
   *  before it stops. */
  export type Activate = (orca: OrcaWorkerApi) => void | Promise<void>
}
