import { useState } from 'react'
import type { JSX } from 'react'

import { defineFixture } from '../../component-fixtures/component-fixture'
import type {
  TopicEventRecord,
  TopicMemberRecord,
  TopicRecord
} from '../../../../shared/topics/topic-schema'
import type { TopicComposerSubmitPayload } from './TopicComposer'
import { TopicView } from './TopicView'

const BASE_TIME = '2026-12-17T14:00:00.000Z'

function makeMember(
  overrides: Partial<TopicMemberRecord> &
    Pick<TopicMemberRecord, 'topicId' | 'participantKind' | 'hostId' | 'participantId' | 'wakeable'>
): TopicMemberRecord {
  return {
    lastReadSeq: 0,
    lastNotifiedSeq: 0,
    joinedAt: BASE_TIME,
    ...overrides
  }
}

function makeEvent(
  overrides: Partial<TopicEventRecord> &
    Pick<TopicEventRecord, 'id' | 'topicId' | 'seq' | 'authorKind' | 'authorId' | 'kind' | 'digest'>
): TopicEventRecord {
  return {
    body: '',
    mentions: [],
    artifacts: [],
    createdAt: BASE_TIME,
    ...overrides
  }
}

const ACTIVE_TOPIC: TopicRecord = {
  id: 'topic-release-sync',
  ownerBotId: 'bot-release-lead',
  title: 'Release 1.5 cross-host smoke check',
  itemUid: 'item_01JFX9K2M4N7P8Q1R2',
  status: 'active',
  createdAt: '2026-12-17T13:15:00.000Z',
  updatedAt: '2026-12-17T14:22:00.000Z'
}

const ACTIVE_MEMBERS: TopicMemberRecord[] = [
  makeMember({
    topicId: ACTIVE_TOPIC.id,
    participantKind: 'human',
    hostId: 'local',
    participantId: 'human-rinai',
    roleLabel: 'Rinai',
    wakeable: false,
    lastReadSeq: 4
  }),
  makeMember({
    topicId: ACTIVE_TOPIC.id,
    participantKind: 'bot',
    hostId: 'local',
    participantId: 'bot-release-lead',
    roleLabel: 'Release Lead',
    wakeable: true,
    lastReadSeq: 4
  }),
  makeMember({
    topicId: ACTIVE_TOPIC.id,
    participantKind: 'worker',
    hostId: 'linux-ci-02',
    participantId: 'worker-linux-build',
    roleLabel: 'Linux Builder',
    wakeable: true,
    lastReadSeq: 3
  }),
  makeMember({
    topicId: ACTIVE_TOPIC.id,
    participantKind: 'bot',
    hostId: 'win-qa-box',
    participantId: 'bot-win-smoke',
    roleLabel: 'Windows Smoke',
    wakeable: true,
    lastReadSeq: 2
  }),
  makeMember({
    topicId: ACTIVE_TOPIC.id,
    participantKind: 'worker',
    hostId: 'mac-sign-01',
    participantId: 'worker-audit-tap',
    roleLabel: 'Audit Observer',
    wakeable: false,
    lastReadSeq: 4
  })
]

const ACTIVE_EVENTS: TopicEventRecord[] = [
  makeEvent({
    id: 'evt-1',
    topicId: ACTIVE_TOPIC.id,
    seq: 1,
    authorKind: 'bot',
    authorId: 'bot-release-lead',
    kind: 'note',
    digest: 'Started release candidate validation across local Mac, Linux CI, and Windows QA',
    body: 'Commit 8f4c12a tagged as v1.5.0-rc.2. Please upload signed installer checksums once smoke checks finish.',
    mentions: ['worker-linux-build', 'bot-win-smoke'],
    createdAt: '2026-12-17T13:20:00.000Z'
  }),
  makeEvent({
    id: 'evt-2',
    topicId: ACTIVE_TOPIC.id,
    seq: 2,
    authorKind: 'worker',
    authorId: 'worker-linux-build',
    kind: 'artifact',
    digest: 'Linux AppImage and deb packages built cleanly with zero native warnings',
    body: 'Verified Node ABI 131 prebuilds and daemon cold start in 180ms.',
    artifacts: ['dist/orca-1.5.0-rc.2-x86_64.AppImage', 'dist/SHA256SUMS.linux.txt'],
    createdAt: '2026-12-17T13:48:00.000Z'
  }),
  makeEvent({
    id: 'evt-3',
    topicId: ACTIVE_TOPIC.id,
    seq: 3,
    authorKind: 'bot',
    authorId: 'bot-win-smoke',
    kind: 'question',
    digest: 'Should Windows installer preserve legacy WSL socket path during upgrade?',
    body: 'Found one existing user profile still referencing the old pipe name before restart.',
    mentions: ['bot-release-lead'],
    createdAt: '2026-12-17T14:05:00.000Z'
  }),
  makeEvent({
    id: 'evt-4',
    topicId: ACTIVE_TOPIC.id,
    seq: 4,
    authorKind: 'human',
    authorId: 'human-rinai',
    kind: 'decision',
    digest: 'Clean cutover to the new daemon socket path; drop the legacy pipe shim',
    body: 'Migration runs once on upgrade and rewrites the endpoint cleanly. Proceed with RC2 sign-off.',
    mentions: ['bot-release-lead', 'bot-win-smoke'],
    createdAt: '2026-12-17T14:22:00.000Z'
  })
]

function InteractiveActiveTopic(): JSX.Element {
  const [topic, setTopic] = useState<TopicRecord>(ACTIVE_TOPIC)
  const [events, setEvents] = useState<TopicEventRecord[]>(ACTIVE_EVENTS)

  const handlePost = (payload: TopicComposerSubmitPayload): void => {
    setEvents((prev) => {
      const nextSeq = prev.length + 1
      return [
        ...prev,
        makeEvent({
          id: `evt-${nextSeq}`,
          topicId: topic.id,
          seq: nextSeq,
          authorKind: 'human',
          authorId: 'human-rinai',
          kind: payload.kind,
          digest: payload.digest,
          body: payload.body,
          mentions: payload.mentions,
          createdAt: '2026-12-17T14:30:00.000Z'
        })
      ]
    })
  }

  return (
    <div className="flex h-[580px] flex-col overflow-hidden rounded-xl border border-border bg-background">
      <TopicView
        topic={topic}
        members={ACTIVE_MEMBERS}
        events={events}
        onPostEvent={handlePost}
        onArchiveTopic={() => setTopic((prev) => ({ ...prev, status: 'archived' }))}
        onOpenItem={() => undefined}
      />
    </div>
  )
}

export const activeMultiHostTopic = defineFixture({
  width: 680,
  render: () => <InteractiveActiveTopic />
})

const EMPTY_TOPIC: TopicRecord = {
  id: 'topic-empty',
  ownerBotId: 'bot-triage',
  title: 'New federation protocol sync',
  status: 'active',
  createdAt: '2026-12-17T15:00:00.000Z',
  updatedAt: '2026-12-17T15:00:00.000Z'
}

const EMPTY_MEMBERS: TopicMemberRecord[] = [
  makeMember({
    topicId: EMPTY_TOPIC.id,
    participantKind: 'human',
    hostId: 'local',
    participantId: 'human-rinai',
    roleLabel: 'Rinai',
    wakeable: false
  }),
  makeMember({
    topicId: EMPTY_TOPIC.id,
    participantKind: 'bot',
    hostId: 'local',
    participantId: 'bot-triage',
    roleLabel: 'Triage Bot',
    wakeable: true
  })
]

export const emptyTopic = defineFixture({
  width: 640,
  render: () => (
    <div className="flex h-[520px] flex-col overflow-hidden rounded-xl border border-border bg-background">
      <TopicView
        topic={EMPTY_TOPIC}
        members={EMPTY_MEMBERS}
        events={[]}
        onPostEvent={() => undefined}
        onArchiveTopic={() => undefined}
      />
    </div>
  )
})

const ARCHIVED_TOPIC: TopicRecord = {
  id: 'topic-archived-incident',
  ownerBotId: 'bot-oncall',
  title: 'Incident 409 — SSH reconnect storm mitigation',
  itemUid: 'item_01JEV883920041',
  status: 'archived',
  createdAt: '2026-12-15T09:00:00.000Z',
  updatedAt: '2026-12-15T11:45:00.000Z'
}

const ARCHIVED_MEMBERS: TopicMemberRecord[] = [
  makeMember({
    topicId: ARCHIVED_TOPIC.id,
    participantKind: 'bot',
    hostId: 'local',
    participantId: 'bot-oncall',
    roleLabel: 'Oncall Coordinator',
    wakeable: true,
    lastReadSeq: 2
  }),
  makeMember({
    topicId: ARCHIVED_TOPIC.id,
    participantKind: 'worker',
    hostId: 'eu-west-dev-01',
    participantId: 'worker-ssh-probe',
    roleLabel: 'SSH Probe',
    wakeable: false,
    lastReadSeq: 2
  })
]

const ARCHIVED_EVENTS: TopicEventRecord[] = [
  makeEvent({
    id: 'arch-evt-1',
    topicId: ARCHIVED_TOPIC.id,
    seq: 1,
    authorKind: 'worker',
    authorId: 'worker-ssh-probe',
    kind: 'artifact',
    digest: 'Captured exponential backoff trace showing duplicate retry timers',
    body: 'Two concurrent keepalive handlers queued independent reconnect attempts after sleep wake.',
    artifacts: ['traces/ssh-reconnect-storm-2026-12-15.json'],
    createdAt: '2026-12-15T09:40:00.000Z'
  }),
  makeEvent({
    id: 'arch-evt-2',
    topicId: ARCHIVED_TOPIC.id,
    seq: 2,
    authorKind: 'bot',
    authorId: 'bot-oncall',
    kind: 'summary',
    digest: 'Archived: single-flight reconnect guard shipped and verified across 40 sleep cycles',
    body: 'Deduplicated reconnect timers in ssh-tunnel-manager and added regression coverage.',
    createdAt: '2026-12-15T11:45:00.000Z'
  })
]

export const archivedTopic = defineFixture({
  width: 640,
  render: () => (
    <div className="flex h-[480px] flex-col overflow-hidden rounded-xl border border-border bg-background">
      <TopicView
        topic={ARCHIVED_TOPIC}
        members={ARCHIVED_MEMBERS}
        events={ARCHIVED_EVENTS}
        onOpenItem={() => undefined}
      />
    </div>
  )
})

const WORST_CASE_TOPIC: TopicRecord = {
  id: 'topic-worst-case-federation-stress-test-000000000000000000000000',
  ownerBotId: 'bot_superlongunbreakableidentifier_macos_arm64_studio_primary',
  title:
    'FederatedMultiHostTopicStressTestWithAnUnusuallyLongUnbreakableTitleSegment_2026_12_17_CrossPlatformVerification',
  itemUid: 'item_unbreakable_identifier_with_extra_segments_01JFX9K2M4N7P8Q1R2S3T4U5V6',
  status: 'active',
  createdAt: '2026-12-17T08:00:00.000Z',
  updatedAt: '2026-12-17T16:59:00.000Z'
}

const WORST_CASE_MEMBERS: TopicMemberRecord[] = [
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'bot',
    hostId: 'local',
    participantId: 'bot_mac_studio_orchestrator_unbreakable_01',
    roleLabel: 'MacStudioPrimaryReleaseCoordinatorWithAnExtremelyLongRoleLabel',
    wakeable: true
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'human',
    hostId: 'local',
    participantId: 'human_principal_engineer_unbreakable_identifier',
    roleLabel: 'AlexandriaMaximilianVonStressTest@corp-internal.example.com',
    wakeable: false
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'worker',
    hostId: 'mac-mini-m4-signing-cluster-us-west-01.internal',
    participantId: 'worker_mac_notarize_01',
    roleLabel: 'macOSNotarizationAndStaplingPipelineWorker',
    wakeable: true
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'bot',
    hostId: 'macbook-pro-16-field-qa',
    participantId: 'bot_mac_ui_audit',
    roleLabel: 'Mac UI Audit',
    wakeable: true
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'worker',
    hostId: 'linux-ubuntu-2404-arm64-runner-01.ci.internal',
    participantId: 'worker_linux_arm64_01',
    roleLabel: 'LinuxARM64ContainerBuildAndPackagingWorker',
    wakeable: true
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'worker',
    hostId: 'linux-debian-bookworm-x64-02',
    participantId: 'worker_linux_x64_02',
    roleLabel: 'Linux x64 Smoke',
    wakeable: true
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'bot',
    hostId: 'linux-fedora-gpu-node-03',
    participantId: 'bot_linux_perf_observer',
    roleLabel: 'Linux Perf Observer',
    wakeable: false
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'worker',
    hostId: 'linux-alpine-musl-04',
    participantId: 'worker_linux_musl_04',
    wakeable: false
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'bot',
    hostId: 'win11-enterprise-24h2-x64-qa-01.corp.local',
    participantId: 'bot_windows_wsl_bridge',
    roleLabel: 'Windows11WSL2BridgeVerificationBotWithNoSpacesInItsDisplayName',
    wakeable: true
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'worker',
    hostId: 'win11-arm64-surface-lab-02',
    participantId: 'worker_windows_arm64_02',
    roleLabel: 'Windows ARM64',
    wakeable: true
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'worker',
    hostId: 'win-server-2025-signing-03',
    participantId: 'worker_windows_authenticode_03',
    roleLabel: 'Authenticode Signer',
    wakeable: false
  }),
  makeMember({
    topicId: WORST_CASE_TOPIC.id,
    participantKind: 'human',
    hostId: 'win11-devbox-04',
    participantId: 'human_release_auditor_readonly',
    roleLabel: 'ReadOnlyReleaseAuditorOnWindowsDevBox',
    wakeable: false
  })
]

const WORST_CASE_EVENTS: TopicEventRecord[] = [
  makeEvent({
    id: 'wc-evt-1',
    topicId: WORST_CASE_TOPIC.id,
    seq: 1,
    authorKind: 'worker',
    authorId: 'worker_linux_arm64_01',
    kind: 'artifact',
    digest:
      'Completed full cross-architecture matrix build across macOS arm64, Ubuntu 24.04 arm64/x64, and Windows 11 24H2 with an intentionally verbose single-line digest that must wrap cleanly without pushing card borders past the scroll container viewport',
    body: 'Artifact checksum verification URL: https://artifacts.internal.example.com/builds/2026/12/17/orca__bot-topic-federation/commit_8f4c12a9e7b6d5c4a3f2e1d0c9b8a7f6/manifest-sha256-complete.json',
    mentions: [
      'bot_mac_studio_orchestrator_unbreakable_01',
      'bot_windows_wsl_bridge',
      'worker_mac_notarize_01'
    ],
    artifacts: [
      'out/release/macos-arm64/Orca-1.5.0-rc.2-notarized-universal-signed.dmg',
      'out/release/windows-x64/OrcaSetup-1.5.0-rc.2-x64-authenticode-verified.exe',
      'out/release/linux-arm64/orca_1.5.0-rc.2_arm64_with_long_unbreakable_filename_segment.deb'
    ],
    createdAt: '2026-12-17T16:12:00.000Z'
  }),
  makeEvent({
    id: 'wc-evt-2',
    topicId: WORST_CASE_TOPIC.id,
    seq: 2,
    authorKind: 'bot',
    authorId: 'bot_windows_wsl_bridge',
    kind: 'question',
    digest:
      'UnbreakableDigestToken_VerifyThatOverflowWrapPreventsHorizontalScrollExplosionInNarrowPanes_0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ',
    body: 'Confirmed Windows 11 24H2 + WSL2 socket handoff succeeded in 94ms. Awaiting final sign-off from macOS signing cluster before promoting topic summary.',
    mentions: ['bot_mac_studio_orchestrator_unbreakable_01'],
    createdAt: '2026-12-17T16:45:00.000Z'
  })
]

export const worstCaseTopic = defineFixture({
  width: 560,
  render: () => (
    <div className="flex h-[620px] flex-col overflow-hidden rounded-xl border border-border bg-background">
      <TopicView
        topic={WORST_CASE_TOPIC}
        members={WORST_CASE_MEMBERS}
        events={WORST_CASE_EVENTS}
        onPostEvent={() => undefined}
        onArchiveTopic={() => undefined}
        onOpenItem={() => undefined}
      />
    </div>
  )
})
