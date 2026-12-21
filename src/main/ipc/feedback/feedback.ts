import { ipcMain } from 'electron'
import type { IpcHandleRegistrar } from '../lazy-ipc-handle-group'
import { validateFeedbackImages } from './feedback-image-attachments'
import type {
  FeedbackSubmitArgs,
  FeedbackSubmitResult
} from '../../../shared/feedback/feedback-submit-contract'
import type { FeedbackDiagnosticBundleAttachment, FeedbackSubmissionType } from './feedback-request'

type InternalFeedbackSubmitArgs = FeedbackSubmitArgs & {
  submissionType?: FeedbackSubmissionType
  diagnosticBundle?: FeedbackDiagnosticBundleAttachment
  feedbackWithoutDiagnosticBundle?: string
}

export async function submitFeedback(
  _args: InternalFeedbackSubmitArgs
): Promise<FeedbackSubmitResult> {
  // Outbound reporting to orca.dev/v1/feedback is disabled in this local-first build.
  return {
    ok: false,
    status: null,
    error: 'Feedback and crash upload to official Karas servers is disabled in this build.'
  }
}

export function registerFeedbackHandlers(ipc: IpcHandleRegistrar = ipcMain): void {
  if (ipc === ipcMain) {
    ipcMain.removeHandler('feedback:submit')
  }
  ipc.handle('feedback:submit', (_event, args: FeedbackSubmitArgs) => {
    if (args.images !== undefined) {
      const imageError = validateFeedbackImages(args.images)
      if (imageError) {
        return { ok: false, status: null, error: imageError }
      }
    }
    return submitFeedback({
      ...args,
      submissionType: 'feedback'
    })
  })
}
