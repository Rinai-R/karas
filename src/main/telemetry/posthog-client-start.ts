/** Desktop passes a first-window scheduler; Electron stays out of this plain-Node module. */
export type StartScheduler = (start: () => void) => void
