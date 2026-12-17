import { HeadlessPluginTriggerService } from '../../plugins/triggers/headless-plugin-trigger-service'

// One started service per runtime; created on first use so runtimes that never ingest a trigger pay nothing.
const services = new WeakMap<object, HeadlessPluginTriggerService>()

/** The runtime's plugin trigger service, started on first use. Installed on the runtime as `getPluginTriggerService`. */
export function runtimePluginTriggerService(this: object): HeadlessPluginTriggerService {
  const existing = services.get(this)
  if (existing) {
    return existing
  }
  const service = new HeadlessPluginTriggerService()
  service.start()
  services.set(this, service)
  return service
}

/** Closes the runtime's plugin trigger service if it started; it stays closed and refuses every later event. */
export function closeRuntimePluginTriggerService(runtime: object): void {
  services.get(runtime)?.close()
}
