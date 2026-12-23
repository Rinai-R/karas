import { UnsealedCredentialNotice } from '../../provider-accounts/UnsealedCredentialNotice'
import type { SecretAtRestProtection } from '../../../../../shared/secure-storage/secret-at-rest-protection'
import { useCallback, useEffect, useRef, useState } from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { getDefaultVoiceSettings } from '../../../../../shared/orca-profiles/constants'
import type { SpeechModelManifest, VoiceSettings } from '../../../../../shared/speech/speech-types'
import { toast } from 'sonner'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { OpenAiTranscriptionKeyDialog } from './OpenAiTranscriptionKeyDialog'
import { OpenAiCompatibleProviderDialog } from './OpenAiCompatibleProviderDialog'
import { OpenAiTranscriptionSettingsRow } from './OpenAiTranscriptionSettingsRow'
import {
  handleVoiceDictationToggle,
  voiceDictationPermissionToasts
} from './voice-dictation-toggle'
import { VoiceCleanupSettings } from './VoiceCleanupSettings'
import type { SourceControlAiSettingsPatch } from '../../../../../shared/source-control/ai/settings/source-control-ai-settings-types'
import { VoiceMicrophoneTestSetting } from './VoiceMicrophoneTestSetting'
import { VoiceRecognitionSettings } from './VoiceRecognitionSettings'
import { VoiceShortcutSetting } from './VoiceShortcutSetting'
import { VoiceSilenceStopSetting } from './VoiceSilenceStopSetting'
import { VoiceTextInsertionSettings } from './VoiceTextInsertionSettings'
import { getVoiceAdvancedSearchEntries } from './voice-advanced-search'
import { matchesSettingsSearch, normalizeSettingsSearchQuery } from '../search/settings-search'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { isSpeechModelDownloading } from './voice-speech-model-rows'
import { VoiceDictationSettings } from './VoiceDictationSettings'
import { startSpeechModelDownload } from './speech-model-download'
import { VoiceModelUnloadSetting } from './VoiceModelUnloadSetting'
import { VoiceSpeechModelSection } from './VoiceSpeechModelSection'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { SettingsGroupDisclosure } from '../section-layout/SettingsGroupDisclosure'
import { VoiceSpeechGpuSetting } from './VoiceSpeechGpuSetting'
import { useTranslate } from '@/i18n/use-translate'
import { readIpcErrorMessage } from '@/runtime/errors/ipc-error'
import { useLanguageReadiness } from '@/i18n/language-readiness'
import { speechModelRatingLanguage } from '../../../../../shared/speech/models/speech-model-quality'
import {
  favorsAccurateSpeechModel,
  suggestSpeechModel
} from '../../../../../shared/speech/models/speech-model-suggestion'
import { appStoreActions } from '@/store/actions'

type VoicePaneProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  writeSourceControlAiSettings: (patch: SourceControlAiSettingsPatch) => Promise<void>
}

export function VoicePane({
  settings,
  updateSettings,
  writeSourceControlAiSettings
}: VoicePaneProps): React.JSX.Element {
  const t = useTranslate()
  // Keep fallback identity stable so parent renders cannot repeat fetch effects.
  const [defaultVoiceSettings] = useState(getDefaultVoiceSettings)
  const voiceSettings = settings.voice ?? defaultVoiceSettings
  const modelStates = useAppStoreKey('modelStates')
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const refreshModelStates = appStoreActions.refreshModelStates
  const markFeatureTipsSeen = appStoreActions.markFeatureTipsSeen
  const systemLanguageTag = useLanguageReadiness((s) => s.detection?.detectedTag)
  // null until main answers, so the status and list never show a state the catalog would contradict.
  const [loadedCatalog, setCatalog] = useState<SpeechModelManifest[] | null>(null)
  const catalog = loadedCatalog ?? []
  const [permissionPending, setPermissionPending] = useState(false)
  const [openAiDialogOpen, setOpenAiDialogOpen] = useState(false)
  const [openAiApiKeyDraft, setOpenAiApiKeyDraft] = useState('')
  const [openAiKeyPending, setOpenAiKeyPending] = useState(false)
  const [openAiKeyProtection, setOpenAiKeyProtection] = useState<SecretAtRestProtection | null>(
    null
  )
  const [pendingCloudModelId, setPendingCloudModelId] = useState<string | null>(null)
  const [compatibleDialogOpen, setCompatibleDialogOpen] = useState(false)
  const mountedRef = useRef(true)
  // Merge async whole-object writes into committed current settings; render snapshots could undo toggles changed during IPC and disable the microphone picker.
  const voiceSettingsRef = useRef(voiceSettings)
  useEffect(() => {
    voiceSettingsRef.current = voiceSettings
  }, [voiceSettings])

  const handlePaneRef = useCallback((node: HTMLDivElement | null): void => {
    mountedRef.current = node !== null
  }, [])

  const updateVoiceSettings = useCallback(
    (updates: Partial<VoiceSettings>): void => {
      updateSettings({
        voice: {
          ...voiceSettingsRef.current,
          ...updates
        }
      })
    },
    [updateSettings]
  )

  useEffect(() => {
    let cancelled = false
    refreshModelStates()
    void window.api.speech
      .getCatalog()
      .then((nextCatalog) => {
        if (!cancelled) {
          setCatalog(nextCatalog)
        }
      })
      .catch(() => {})
    void window.api.speech
      .getOpenAiApiKeyStatus()
      .then((status) => {
        if (cancelled) {
          return
        }
        setOpenAiKeyProtection(status.protection)
        if (status.configured !== voiceSettings.openAiApiKeyConfigured) {
          updateVoiceSettings({ openAiApiKeyConfigured: status.configured })
          refreshModelStates()
        }
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [refreshModelStates, updateVoiceSettings, voiceSettings.openAiApiKeyConfigured])

  useEffect(() => {
    const cleanup = window.api.speech.onDownloadProgress(() => {
      refreshModelStates()
    })
    return cleanup
  }, [refreshModelStates])

  const toggleVoiceDictation = async (alongside?: Partial<VoiceSettings>): Promise<void> => {
    await handleVoiceDictationToggle({
      voiceEnabled: voiceSettings.enabled,
      markFeatureTipsSeen,
      updateVoiceSettings: (updates) => updateVoiceSettings({ ...alongside, ...updates }),
      requestMicrophonePermission: () =>
        window.api.developerPermissions.request({ id: 'microphone' }),
      setPermissionPending,
      isMounted: () => mountedRef.current,
      ...voiceDictationPermissionToasts
    })
  }

  const selectedModel = catalog.find((m) => m.id === voiceSettings.sttModel)

  const compatibleModel = catalog.find((m) => m.provider === 'openai-compatible')
  const compatibleConfigured =
    compatibleModel !== undefined &&
    modelStates.some((s) => s.id === compatibleModel.id && s.status === 'ready')

  const openOpenAiDialog = (modelId: string | null = null): void => {
    setPendingCloudModelId(modelId)
    setOpenAiApiKeyDraft('')
    setOpenAiDialogOpen(true)
  }

  const openCompatibleDialog = (modelId: string | null): void => {
    setPendingCloudModelId(modelId)
    setCompatibleDialogOpen(true)
  }

  const openCloudSetup = (modelId: string): void => {
    if (catalog.find((m) => m.id === modelId)?.provider === 'openai-compatible') {
      openCompatibleDialog(modelId)
    } else {
      openOpenAiDialog(modelId)
    }
  }

  const handleCompatibleSaved = (): void => {
    if (pendingCloudModelId) {
      updateVoiceSettings({ sttModel: pendingCloudModelId })
    }
    setPendingCloudModelId(null)
    refreshModelStates()
  }

  const removeCompatibleProvider = async (): Promise<void> => {
    try {
      await window.api.speech.clearOpenAiCompatibleProvider()
      if (selectedModel?.provider === 'openai-compatible') {
        updateVoiceSettings({ sttModel: '' })
      }
      refreshModelStates()
    } catch (err) {
      toast.error(
        readIpcErrorMessage(err) ??
          t(
            'components.settings.voice.openAiCompatible.updateFailed',
            'Could not update the provider'
          )
      )
    }
  }

  const saveOpenAiApiKey = async (): Promise<void> => {
    setOpenAiKeyPending(true)
    try {
      await window.api.speech.saveOpenAiApiKey(openAiApiKeyDraft)
      updateVoiceSettings({
        openAiApiKeyConfigured: true,
        sttModel: pendingCloudModelId ?? voiceSettings.sttModel
      })
      await refreshModelStates()
      setOpenAiDialogOpen(false)
      setOpenAiApiKeyDraft('')
      setPendingCloudModelId(null)
      toast.success(t('auto.components.settings.VoicePane.506df81ba6', 'OpenAI API key saved'))
    } catch (err) {
      toast.error(
        readIpcErrorMessage(err) ??
          t('auto.components.settings.VoicePane.8572bbb537', 'Failed to save OpenAI API key')
      )
    } finally {
      if (mountedRef.current) {
        setOpenAiKeyPending(false)
      }
    }
  }

  const clearOpenAiApiKey = async (): Promise<void> => {
    setOpenAiKeyPending(true)
    try {
      await window.api.speech.clearOpenAiApiKey()
      updateVoiceSettings({
        openAiApiKeyConfigured: false,
        sttModel: selectedModel?.provider === 'openai' ? '' : voiceSettings.sttModel
      })
      await refreshModelStates()
      setOpenAiDialogOpen(false)
      setOpenAiApiKeyDraft('')
      setPendingCloudModelId(null)
      toast.success(t('auto.components.settings.VoicePane.37aba8bb63', 'OpenAI API key cleared'))
    } catch (err) {
      toast.error(
        err instanceof Error
          ? err.message
          : t('auto.components.settings.VoicePane.62d2a84d31', 'Failed to clear OpenAI API key')
      )
    } finally {
      if (mountedRef.current) {
        setOpenAiKeyPending(false)
      }
    }
  }

  const selectedState = modelStates.find((s) => s.id === voiceSettings.sttModel)
  const ratingLanguage =
    speechModelRatingLanguage(
      voiceSettings.dictationLanguage,
      systemLanguageTag ?? undefined,
      settings.uiLanguage
    ) ?? 'en'
  const platform = window.api.platform?.get()
  const suggestedModel = suggestSpeechModel(catalog, ratingLanguage, {
    selectedModelId: voiceSettings.sttModel,
    favorAccuracy: favorsAccurateSpeechModel(platform, voiceSettings.speechGpu)
  })

  const setUpDictation = (): void => {
    if (!suggestedModel) {
      return
    }
    // Select and download first, so the download runs while the OS asks for the microphone.
    const selection = { sttModel: suggestedModel.id }
    updateVoiceSettings(selection)
    startSpeechModelDownload(suggestedModel.id, refreshModelStates)
    if (!voiceSettings.enabled) {
      // The enable write repeats the selection: it can land before the first write's reply refreshes the ref.
      void toggleVoiceDictation(selection)
    }
  }

  // Recommend a model only while dictation has none to use or already on its way.
  const setUpModel =
    selectedState?.status === 'ready' ||
    selectedState?.needsUpdate ||
    isSpeechModelDownloading(selectedState)
      ? undefined
      : suggestedModel

  return (
    <div ref={handlePaneRef} className="flex flex-col gap-9">
      <VoiceDictationSettings
        voiceSettings={voiceSettings}
        catalogLoaded={loadedCatalog !== null}
        selectedModel={selectedModel}
        selectedState={selectedState}
        permissionPending={permissionPending}
        onToggleVoiceDictation={() => void toggleVoiceDictation()}
        onUpdateVoiceSettings={updateVoiceSettings}
      />

      <VoiceRecognitionSettings
        voiceSettings={voiceSettings}
        catalog={loadedCatalog}
        modelStates={modelStates}
        selectedModel={selectedModel}
        setUpModel={setUpModel}
        setUpPending={permissionPending}
        onSetUp={setUpDictation}
        onUpdateVoiceSettings={updateVoiceSettings}
      />

      <VoiceTextInsertionSettings
        voiceSettings={voiceSettings}
        onUpdateVoiceSettings={updateVoiceSettings}
      />

      <SettingsGroup>
        <SettingsGroupDisclosure
          forceOpen={
            normalizeSettingsSearchQuery(searchQuery) !== '' &&
            matchesSettingsSearch(searchQuery, getVoiceAdvancedSearchEntries())
          }
          flush
        >
          <VoiceShortcutSetting />
          <VoiceMicrophoneTestSetting
            voiceSettings={voiceSettings}
            readyModel={selectedState?.status === 'ready' ? selectedModel : undefined}
          />
          <VoiceSilenceStopSetting
            voiceSettings={voiceSettings}
            onUpdateVoiceSettings={updateVoiceSettings}
          />
          <SettingsSwitchRow
            label={t(
              'components.settings.voice.vocabulary.repoNameHint',
              'Use the repo name as a hint'
            )}
            description={t(
              'components.settings.voice.vocabulary.repoNameHintDescription',
              "Helps recognize the repo's name."
            )}
            checked={voiceSettings.dictationRepoNameHint !== false}
            onChange={(dictationRepoNameHint) => updateVoiceSettings({ dictationRepoNameHint })}
          />
          <VoiceSpeechGpuSetting
            voiceSettings={voiceSettings}
            onUpdateVoiceSettings={updateVoiceSettings}
          />
          <VoiceModelUnloadSetting
            voiceSettings={voiceSettings}
            selectedModel={selectedModel}
            onUpdateVoiceSettings={updateVoiceSettings}
          />
          {loadedCatalog ? (
            <VoiceSpeechModelSection
              voiceSettings={voiceSettings}
              catalog={catalog}
              modelStates={modelStates}
              ratingLanguage={ratingLanguage}
              setUpModelId={setUpModel?.id}
              setUpPending={permissionPending}
              onSetUp={setUpDictation}
              onUpdateVoiceSettings={updateVoiceSettings}
              onOpenCloudSetup={openCloudSetup}
              onRefreshModelStates={refreshModelStates}
              cloudSettings={
                <>
                  {voiceSettings.openAiApiKeyConfigured ? (
                    <>
                      <div data-settings-row="" className="py-3 empty:hidden">
                        <UnsealedCredentialNotice
                          protection={openAiKeyProtection}
                          credentialName={t(
                            'auto.components.settings.VoicePane.openAiKeyName',
                            'Your OpenAI transcription key'
                          )}
                        />
                      </div>
                      <OpenAiTranscriptionSettingsRow
                        configured
                        disabled={openAiKeyPending}
                        onConfigure={() => openOpenAiDialog(null)}
                        onClear={() => void clearOpenAiApiKey()}
                      />
                    </>
                  ) : null}
                  {compatibleConfigured ? (
                    <OpenAiTranscriptionSettingsRow
                      variant="compatible"
                      configured
                      disabled={false}
                      onConfigure={() => openCompatibleDialog(null)}
                      onClear={() => void removeCompatibleProvider()}
                    />
                  ) : null}
                </>
              }
            />
          ) : null}
          <VoiceCleanupSettings
            settings={settings}
            voiceSettings={voiceSettings}
            onUpdateVoiceSettings={updateVoiceSettings}
            writeSourceControlAiSettings={writeSourceControlAiSettings}
          />
        </SettingsGroupDisclosure>
      </SettingsGroup>

      <OpenAiCompatibleProviderDialog
        open={compatibleDialogOpen}
        onOpenChange={setCompatibleDialogOpen}
        onSaved={handleCompatibleSaved}
      />

      <OpenAiTranscriptionKeyDialog
        open={openAiDialogOpen}
        configured={voiceSettings.openAiApiKeyConfigured}
        apiKeyDraft={openAiApiKeyDraft}
        pending={openAiKeyPending}
        onOpenChange={setOpenAiDialogOpen}
        onApiKeyDraftChange={setOpenAiApiKeyDraft}
        onSave={() => void saveOpenAiApiKey()}
        onClear={() => void clearOpenAiApiKey()}
      />
    </div>
  )
}
