import type { RuntimeLeafRecord } from '../records/runtime-terminal-state-records'
import type { TerminalPaneCandidates } from './terminal-pane-candidates'
import {
  buildPatchedLeaves,
  buildReplacedLeaves,
  clearLeafRecordsMap,
  removeLeafFromRecords,
  type CanonicalLeafEntry,
  type WorkspaceLeafOrderScope
} from './leaf-record-patch'
import { WorkspacePartitionedMap } from './workspace-partitioned-map'

type MutableLeaf = { -readonly [K in keyof RuntimeLeafRecord]: RuntimeLeafRecord[K] }

type LeafIdentityContext = {
  paneCandidates: TerminalPaneCandidates
  changed: (binding?: boolean) => void
  structureChanged: () => void
}

/** Owns the current graph leaves and their terminal handle bindings. */
export class TerminalLeafIdentity {
  private leafRecords: WorkspacePartitionedMap<MutableLeaf> =
    WorkspacePartitionedMap.empty<MutableLeaf>()
  private readonly leafBindings = new Map<string, string>()
  private readonly ownedLeaves = new WeakMap<RuntimeLeafRecord, MutableLeaf>()
  readonly bindings: ReadonlyMap<string, string> = this.leafBindings

  constructor(private readonly context: LeafIdentityContext) {}

  get records(): ReadonlyMap<string, RuntimeLeafRecord> {
    return this.leafRecords
  }

  replaceLeaves = (inputs: ReadonlyMap<string, RuntimeLeafRecord>): void => {
    const replaced = buildReplacedLeaves(
      inputs,
      this.leafRecords,
      this.ownedLeaves,
      this.context.paneCandidates.leaves
    )
    if (!replaced) {
      return
    }
    this.leafRecords = replaced
    this.context.structureChanged()
    this.context.changed(false)
  }

  /** Copy-on-write patch preserves canonical leaf order. */
  patchLeaves = (
    upserts: ReadonlyMap<string, RuntimeLeafRecord>,
    removedKeys: readonly string[],
    canonicalLeaves?: readonly CanonicalLeafEntry[] | (() => readonly CanonicalLeafEntry[]),
    workspaceScope?: WorkspaceLeafOrderScope
  ): boolean => {
    for (const key of removedKeys) {
      this.context.paneCandidates.leaves.delete(key)
    }
    const next = buildPatchedLeaves(
      this.leafRecords,
      upserts,
      removedKeys,
      this.ownedLeaves,
      this.context.paneCandidates.leaves,
      canonicalLeaves,
      workspaceScope
    )
    if (next) {
      this.leafRecords = next
    }
    if (next) {
      this.context.structureChanged()
      this.context.changed(false)
    }
    return next !== null
  }

  updateLeafConnected = (record: RuntimeLeafRecord, connected: boolean): void => {
    const owned = this.ownedLeaves.get(record)
    if (owned && owned.connected !== connected) {
      owned.connected = connected
      this.context.changed()
    }
  }

  removeLeaf = (key: string): boolean => {
    this.context.paneCandidates.leaves.delete(key)
    const { next, removed } = removeLeafFromRecords(this.leafRecords, key)
    this.leafRecords = next
    if (removed) {
      this.context.changed()
      this.context.structureChanged()
    }
    return removed
  }
  clearLeaves = (): void => {
    const hadAny = this.leafRecords.size > 0
    this.context.paneCandidates.leaves.clear()
    this.leafRecords = clearLeafRecordsMap()
    if (hadAny) {
      this.context.changed()
      this.context.structureChanged()
    }
  }

  bindLeaf = (key: string, handle: string): void => {
    if (this.leafBindings.get(key) !== handle) {
      this.leafBindings.set(key, handle)
      this.context.changed()
    }
  }
  unbindLeaf = (key: string): boolean => {
    const removed = this.leafBindings.delete(key)
    if (removed) {
      this.context.changed()
    }
    return removed
  }
  clearLeafBindings = (): void => {
    if (this.leafBindings.size > 0) {
      this.leafBindings.clear()
      this.context.changed()
    }
  }
}
